//! Claude Code, natively: `claude-pool -p --model <m> --output-format stream-json|json [--resume <ref>]`, the prompt
//! on stdin, the NDJSON stream read line by line as it comes (text, the session id that is the native thread, the
//! final result with its `modelUsage`), the answering model verified against the one asked, refusals and limits
//! given their words. A warm wake resumes the native thread; an idle session holds no process (print mode exits
//! after each turn), so parking keeps the reference alone; a run is cancelled through its process group.

use super::{
    Bridge, DriverError, HarnessDriver, ParkReceipt, ProbeReport, SessionRef, TurnEvent, TurnObserver,
    TurnOutcome, TurnRequest, WORD_NO_HARNESS, WORD_WRONG_MODEL, last_json, resolve_bin,
};
use crate::kagebunshin::HarnessKind;
use crate::kagebunshin::process::{RunSpec, run_group};
use serde_json::Value;
use std::time::Duration;

pub const SETTINGS: &str = r#"{"hooks": {}, "verbose": false}"#;

pub struct ClaudeCodeDriver {
    pub bin: String,
    /// `stream-json` (incremental) or `json` (one object at the end).
    pub stream_json: bool,
    pub grace: Duration,
    pub tick: Duration,
    buffered: Vec<TurnEvent>,
}

impl ClaudeCodeDriver {
    pub fn new(bin: &str) -> Self {
        Self {
            bin: bin.into(),
            stream_json: true,
            grace: Duration::from_secs(8),
            tick: Duration::from_millis(100),
            buffered: Vec::new(),
        }
    }

    pub fn argv(&self, req: &TurnRequest, session: &SessionRef) -> Vec<String> {
        let mut argv = vec![
            self.bin.clone(),
            "-p".into(),
            "--model".into(),
            req.tuple.model.clone(),
            "--settings".into(),
            SETTINGS.into(),
            "--dangerously-skip-permissions".into(),
            "--output-format".into(),
            if self.stream_json { "stream-json" } else { "json" }.into(),
        ];
        if self.stream_json {
            argv.push("--verbose".into());
        }
        if let Some(native) = &session.native_ref {
            argv.extend(["--resume".into(), native.clone()]);
        }
        argv
    }
}

/// The events one NDJSON line of `stream-json` says.
pub fn parse_stream_line(line: &str) -> Vec<TurnEvent> {
    let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
        return vec![];
    };
    let mut out = vec![];
    if let Some(id) = v["session_id"].as_str()
        && v["type"] == "system"
    {
        out.push(TurnEvent::NativeRef {
            native_ref: id.into(),
        });
    }
    if v["type"] == "assistant"
        && let Some(blocks) = v.pointer("/message/content").and_then(Value::as_array)
    {
        for block in blocks {
            match block["type"].as_str() {
                Some("text") => out.push(TurnEvent::Text {
                    text: block["text"].as_str().unwrap_or("").into(),
                }),
                Some("thinking") => out.push(TurnEvent::Reasoning {
                    text: block["thinking"].as_str().unwrap_or("").into(),
                }),
                Some("tool_use") => out.push(TurnEvent::ToolCall {
                    name: block["name"].as_str().unwrap_or("").into(),
                    args: block["input"].clone(),
                }),
                _ => {}
            }
        }
    }
    if v["type"] == "result" && v.get("usage").is_some() {
        out.push(TurnEvent::Usage {
            usage: v["usage"].clone(),
        });
    }
    out
}

/// The end of a Claude-shaped answer (Claude Code `result`, and any harness printing the same object): a refusal,
/// an error, no text, or another model answering fails it.
pub fn said(a: &Value, model: &str) -> TurnOutcome {
    let text = a["result"].as_str().unwrap_or("").trim().to_owned();
    let stop = a["stop_reason"].as_str();
    if a["is_error"].as_bool().unwrap_or(false) || text.is_empty() || stop == Some("refusal") {
        let shown: String = if text.is_empty() {
            "no text".into()
        } else {
            text.chars().take(2000).collect()
        };
        return TurnOutcome::classified(
            format!("{shown} (stop_reason {stop:?}, api_error_status {})", a["api_error_status"]),
            stop,
        );
    }
    let usage = a.get("modelUsage").and_then(Value::as_object);
    if let Some(m) = usage
        && !m.is_empty()
        && !m.keys().any(|k| k.starts_with(model))
    {
        let names: Vec<_> = m.keys().cloned().collect();
        return TurnOutcome::failed(WORD_WRONG_MODEL, format!("another model answered: {}", names.join(", ")));
    }
    let served = a["model"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            usage.map(|m| {
                let mut ks: Vec<&String> = m.keys().collect();
                ks.sort_by_key(|k| !k.starts_with(model));
                ks.iter().map(|k| k.as_str()).collect::<Vec<_>>().join(", ")
            })
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| model.to_owned());
    TurnOutcome::Report {
        text,
        served_model: served,
        native_ref: a["session_id"].as_str().map(str::to_owned),
        usage: a.get("modelUsage").or(a.get("usage")).cloned().unwrap_or(Value::Null),
    }
}

/// The end of a whole run of a Claude-shaped harness.
pub fn finish(lines: &[String], model: &str, code: Option<i32>, cancelled: bool, stderr: &str) -> TurnOutcome {
    if cancelled {
        return TurnOutcome::Cancelled;
    }
    // The last `result` event of the stream, or the one object of json mode.
    let result = lines
        .iter()
        .rev()
        .filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
        .find(|v| v["type"] == "result" || v.get("result").is_some())
        .or_else(|| last_json(lines));
    match result {
        Some(a) => said(&a, model),
        None => {
            let tail: String = stderr.split_whitespace().collect::<Vec<_>>().join(" ");
            let tail: String = tail.chars().rev().take(300).collect::<String>().chars().rev().collect();
            TurnOutcome::classified(format!("no answer (exit {code:?}): {tail}"), None)
        }
    }
}

impl HarnessDriver for ClaudeCodeDriver {
    fn kind(&self) -> HarnessKind {
        HarnessKind::ClaudeCode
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
        Ok(SessionRef {
            harness: self.kind(),
            instance: self.bin.clone(),
            native_ref: req.native_ref.clone(),
            resumed: req.native_ref.is_some(),
        })
    }

    fn submit_turn(&mut self, session: &SessionRef, req: &TurnRequest, obs: &mut dyn TurnObserver) -> TurnOutcome {
        let mut spec = RunSpec::new(self.argv(req, session));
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
            parse_line: parse_stream_line,
            buffered: Vec::new(),
        };
        let exit = run_group(&spec, &mut bridge);
        self.buffered.append(&mut bridge.buffered);
        match exit {
            Ok(exit) => finish(&exit.lines, &req.tuple.model, exit.code, exit.cancelled, &exit.stderr_tail),
            Err(e) => TurnOutcome::classified(format!("could not start {}: {e}", self.bin), None),
        }
    }

    fn stream_events(&mut self) -> Vec<TurnEvent> {
        std::mem::take(&mut self.buffered)
    }

    fn park(&mut self, session: &SessionRef) -> Result<ParkReceipt, DriverError> {
        // Print mode exits after each turn: nothing to release but the reference to keep.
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
pub(crate) mod tests {
    use super::*;
    use crate::kagebunshin::drivers::{Collect, run_turn};
    use crate::kagebunshin::process::{cancel_token, group_gone};
    use crate::kagebunshin::{Effort, ForkArchetype, ModelHarnessTuple};
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::Ordering;

    pub(crate) fn script(dir: &std::path::Path, name: &str, body: &str) -> String {
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.display().to_string()
    }

    fn request(dir: &std::path::Path, native: Option<&str>) -> TurnRequest {
        TurnRequest {
            run_id: "run-claude".into(),
            archetype: ForkArchetype::WoodClone,
            tuple: ModelHarnessTuple::new("claude-opus-5-5", HarnessKind::ClaudeCode, Effort::High),
            prompt: "the brief".into(),
            workdir: dir.to_path_buf(),
            native_ref: native.map(str::to_owned),
            env: vec![],
            depth: 0,
            cancel: cancel_token(),
        }
    }

    #[test]
    fn a_stream_json_turn_streams_text_resumes_and_verifies_the_model() {
        let dir = tempfile::tempdir().unwrap();
        let args = dir.path().join("args");
        let bin = script(
            dir.path(),
            "claude",
            &format!(
                r#"echo "$@" > {args}; read prompt
echo '{{"type":"system","subtype":"init","session_id":"sess-9"}}'
echo '{{"type":"assistant","message":{{"content":[{{"type":"text","text":"part one"}}]}}}}'
sleep 0.2
echo '{{"type":"result","subtype":"success","is_error":false,"result":"final report","session_id":"sess-9","modelUsage":{{"claude-opus-5-5-2027":{{}}}}}}'"#,
                args = args.display()
            ),
        );
        let mut driver = ClaudeCodeDriver::new(&bin);
        driver.tick = Duration::from_millis(20);
        assert!(driver.probe().unwrap().ready);
        let mut obs = Collect::default();
        let out = run_turn(&mut driver, &request(dir.path(), Some("sess-8")), &mut obs);
        let TurnOutcome::Report { text, native_ref, served_model, .. } = out else {
            panic!("{out:?}")
        };
        assert_eq!(text, "final report");
        assert_eq!(native_ref.as_deref(), Some("sess-9"));
        assert_eq!(served_model, "claude-opus-5-5-2027");
        assert!(obs.events.contains(&TurnEvent::Text { text: "part one".into() }));
        assert!(obs.events.contains(&TurnEvent::NativeRef { native_ref: "sess-9".into() }));
        assert!(obs.ticks >= 3, "the heartbeat ticks while the turn runs");
        let argv = std::fs::read_to_string(&args).unwrap();
        assert!(argv.contains("--resume sess-8") && argv.contains("--output-format stream-json"));
        assert!(!driver.stream_events().is_empty());
    }

    #[test]
    fn refusals_limits_and_wrong_models_fail_with_their_words() {
        let refusal = serde_json::json!({"result": "I can't", "stop_reason": "refusal"});
        assert_eq!(said(&refusal, "claude").word(), Some(super::super::WORD_REFUSED));
        let limit = serde_json::json!({"is_error": true, "result": "You've hit your limit · resets 5pm"});
        assert!(said(&limit, "claude").is_rate_limited());
        let other = serde_json::json!({"result": "x", "modelUsage": {"claude-haiku": {}}});
        assert_eq!(said(&other, "claude-opus").word(), Some(WORD_WRONG_MODEL));
    }

    #[test]
    fn a_stop_mid_turn_kills_the_turns_process_group() {
        let dir = tempfile::tempdir().unwrap();
        let bin = script(
            dir.path(),
            "claude",
            r#"echo '{"type":"system","subtype":"init","session_id":"s"}'; sleep 30 & wait"#,
        );
        let mut driver = ClaudeCodeDriver::new(&bin);
        driver.grace = Duration::from_millis(200);
        let req = request(dir.path(), None);
        let cancel = req.cancel.clone();
        struct StopOnRef(crate::kagebunshin::process::CancelToken, Option<i32>);
        impl TurnObserver for StopOnRef {
            fn event(&mut self, e: TurnEvent) {
                match e {
                    TurnEvent::Started { pgid, .. } => self.1 = Some(pgid),
                    TurnEvent::NativeRef { .. } => self.0.store(true, Ordering::Release),
                    _ => {}
                }
            }
        }
        let mut obs = StopOnRef(cancel, None);
        let out = run_turn(&mut driver, &req, &mut obs);
        assert_eq!(out, TurnOutcome::Cancelled);
        assert!(group_gone(obs.1.unwrap()));
    }
}
