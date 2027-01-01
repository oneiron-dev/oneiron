//! Live HTTP release checks. Only a pure read may be repeated. Held writes
//! remember governing grants and visible rows, never a replayable request.

use super::{CallMeta, CallParams, Replies, Server, current};
use serde_json::{Value, json};

pub(super) enum PageRelease {
    /// Pure side-effect-free read verb: re-verify live governing grant and exact read output.
    Read {
        verb: String,
        request: String,
        expected_output: Value,
    },
    /// Write, effectful, or spending verb: never re-executed; re-verify live governing grant(s)
    /// and any initially readable created-row probes via pure `memory.read_row`.
    Write {
        governing_verbs: Vec<String>,
        row_probes: Vec<RowProbe>,
    },
    /// Server `help` tool: pure read-only re-check against live `pack.list_verbs`.
    Help(CallParams),
    /// Origin could not establish a valid current release contract -> refuse on page.
    Unavailable,
}

pub(super) struct RowProbe {
    table: &'static str,
    key: Vec<u8>,
}

pub(super) enum PageOrigin {
    None,
    Tool(CallMeta),
    Help(CallParams),
}

fn verb_granted_here<'a>(verbs: &'a [Value], name: &str) -> Option<&'a Value> {
    verbs
        .iter()
        .find(|entry| current::granted_here(entry, name))
}

fn is_pure_read_verb(entry: &Value) -> bool {
    entry.get("writes") == Some(&Value::Bool(false))
        && entry.get("spends") == Some(&Value::Bool(false))
        && entry.get("class").is_none_or(Value::is_null)
        && entry
            .get("effects")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
}

fn decode_id_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() != 66 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = Vec::with_capacity(33);
    for pair in text.as_bytes().chunks_exact(2) {
        let hex_pair = std::str::from_utf8(pair).ok()?;
        out.push(u8::from_str_radix(hex_pair, 16).ok()?);
    }
    Some(out)
}

fn read_row_request(server: &Server, probe: &RowProbe) -> Option<String> {
    let place = server.place.as_deref()?;
    let args = json!({"table": probe.table, "key": probe.key});
    Some(format!(
        "{{\"verb\":\"memory.read_row\",\"place\":{place},\"args\":{args}}}"
    ))
}

fn reply_is_visible_row(reply: &Value) -> bool {
    reply.pointer("/result/answer").and_then(Value::as_str) == Some("done")
        && reply
            .pointer("/result/output")
            .is_some_and(Value::is_object)
}

fn rows_visible(server: &Server, probes: &[RowProbe]) -> Vec<bool> {
    if probes.is_empty() {
        return Vec::new();
    }
    let Some(requests): Option<Vec<String>> = probes
        .iter()
        .map(|probe| read_row_request(server, probe))
        .collect()
    else {
        return vec![false; probes.len()];
    };
    match server.ask_batch(&requests) {
        Ok(replies) if replies.len() == probes.len() => {
            replies.iter().map(reply_is_visible_row).collect()
        }
        _ => vec![false; probes.len()],
    }
}

impl PageOrigin {
    pub(super) fn capture(self, server: &Server) -> PageRelease {
        match self {
            Self::None => PageRelease::Unavailable,
            Self::Help(call) => PageRelease::Help(call),
            Self::Tool(mut meta) => {
                let Ok(verbs) = server.verbs() else {
                    return PageRelease::Unavailable;
                };
                let Some(entry) = verb_granted_here(&verbs, &meta.verb) else {
                    return PageRelease::Unavailable;
                };
                if is_pure_read_verb(entry)
                    && let Some(expected_output) = meta.done_output.take()
                {
                    return PageRelease::Read {
                        verb: meta.verb,
                        request: meta.read_request,
                        expected_output,
                    };
                }
                let code = matches!(meta.verb.as_str(), "codemode.execute" | "codemode.resume");
                let mut governing_verbs = vec![meta.verb];
                if code
                    && let Some(raw) = meta.args_raw.as_deref()
                    && let Ok(parsed) = serde_json::from_str::<Value>(raw)
                    && let Some(imports) = parsed.get("imports").and_then(Value::as_array)
                {
                    for item in imports {
                        if let Some(name) = item.as_str()
                            && verb_granted_here(&verbs, name).is_some()
                            && !governing_verbs.iter().any(|v| v == name)
                        {
                            governing_verbs.push(name.to_string());
                        }
                    }
                }
                let mut row_probes = Vec::new();
                let can_read_row =
                    verb_granted_here(&verbs, "memory.read_row").is_some_and(is_pure_read_verb);
                if can_read_row
                    && let Some(out_obj) = meta.done_output.as_ref().and_then(Value::as_object)
                {
                    let mut candidates = Vec::new();
                    for (field, table) in [
                        ("note", "memory.entity"),
                        ("task", "memory.entity"),
                        ("run", "memory.record"),
                        ("record", "memory.record"),
                    ] {
                        if let Some(id_hex) = out_obj.get(field).and_then(Value::as_str)
                            && let Some(key) = decode_id_hex(id_hex)
                        {
                            candidates.push(RowProbe { table, key });
                        }
                    }
                    let visible = rows_visible(server, &candidates);
                    for (probe, is_vis) in candidates.into_iter().zip(visible) {
                        if is_vis {
                            row_probes.push(probe);
                        }
                    }
                }
                PageRelease::Write {
                    governing_verbs,
                    row_probes,
                }
            }
        }
    }
}

impl PageRelease {
    pub(super) fn verify(
        &self,
        server: &Server,
        replies: &Replies,
        text: &str,
    ) -> Result<(), String> {
        let denied = || {
            "reply_more.refused: governing grant or source visibility can no longer be established; call the tool again"
            .to_string()
        };
        match self {
            Self::Unavailable => Err(denied()),
            Self::Help(call) => {
                let fresh = server.help(replies, call).map_err(|_| denied())?;
                if fresh.pointer("/content/0/text").and_then(Value::as_str) != Some(text) {
                    return Err(denied());
                }
                Ok(())
            }
            PageRelease::Read {
                verb,
                request,
                expected_output,
            } => {
                let verbs = server.verbs().map_err(|_| denied())?;
                let entry = verb_granted_here(&verbs, verb).ok_or_else(denied)?;
                if !is_pure_read_verb(entry) {
                    return Err(denied());
                }
                let reply = server.ask(request).map_err(|_| denied())?;
                if reply.pointer("/result/answer").and_then(Value::as_str) != Some("done") {
                    return Err(denied());
                }
                let output = reply.pointer("/result/output").unwrap_or(&Value::Null);
                if output != expected_output {
                    return Err(denied());
                }
                Ok(())
            }
            PageRelease::Write {
                governing_verbs,
                row_probes,
            } => {
                let verbs = server.verbs().map_err(|_| denied())?;
                for verb in governing_verbs {
                    if verb_granted_here(&verbs, verb).is_none() {
                        return Err(denied());
                    }
                }
                if !row_probes.is_empty() {
                    let read_entry =
                        verb_granted_here(&verbs, "memory.read_row").ok_or_else(denied)?;
                    if !is_pure_read_verb(read_entry) {
                        return Err(denied());
                    }
                    if !rows_visible(server, row_probes).into_iter().all(|ok| ok) {
                        return Err(denied());
                    }
                }
                Ok(())
            }
        }
    }
}
