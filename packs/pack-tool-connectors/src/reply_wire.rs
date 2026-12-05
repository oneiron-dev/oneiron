// PORTED FROM crates/oneiron-server/src/connector_call_host/reply_read.rs @ fc850abbb26
//! A tool server's wire, as values: the headers of one POST of a JSON body (the old `json_wire.rs`), one reply
//! body read as JSON or as an event stream until the response that answers the request, the tool's reply that
//! answer carries, and the remote task an answer may name instead (the old `remote_task.rs`, fix 7960). The host's
//! transport sends and reads the bytes (`tools.exit`); nothing here waits or keeps a connection.

use core_pack_api::base::register::Refusal;
use serde_json::Value;

use crate::bounds::ParseBounds;
use crate::http_call::ToolReply;

/// The session header a tool server names its session by.
pub const SESSION_HEADER: &str = "mcp-session-id";

/// What a request accepts: a JSON body or an event stream.
pub const ACCEPT_BOTH: &str = "application/json, text/event-stream";

/// A task's polling hint is in milliseconds.
const POLL_INTERVAL_MILLIS_PER_SEC: u64 = 1_000;

/// The headers of one POST of a JSON body, beside the credential the broker places: the content type, what it
/// accepts, and the session when there is one.
pub fn json_post_headers(session: Option<&str>) -> Vec<(&'static str, String)> {
    let mut headers = vec![("content-type", "application/json".to_owned()), ("accept", ACCEPT_BOTH.to_owned())];
    if let Some(session) = session {
        headers.push((SESSION_HEADER, session.to_owned()));
    }
    headers
}

/// Why a reply is not read: it does not read (no JSON, a broken event, past `reply_bytes`), or the server asked
/// something of its own inside it (a request with an id: an elicitation, a sampling) that this build does not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyFault {
    Unreadable,
    ServerAsked,
}

impl ReplyFault {
    /// The refusal of this fault: `unreadable` for a reply that does not read, `tools.server_asked` for a server's
    /// own request. Nothing is sent for the request, and the read does not go on past it.
    pub fn refusal(self, unreadable: Refusal) -> Refusal {
        match self {
            ReplyFault::Unreadable => unreadable,
            ReplyFault::ServerAsked => Refusal::new(crate::words::SERVER_ASKED, "the server asked something of its own inside its reply, which this build does not answer; nothing was sent for it"),
        }
    }
}

/// One event of a reply stream.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamEvent {
    /// The response that answers the request, and its own bytes.
    Answer(Value, Vec<u8>),
    /// A server request.
    Request(Value),
    /// The stream ended without answering.
    End,
}

/// An event stream read event by event over the bytes the host read, each event whole whatever its size (fix
/// 8227): only a message that does not parse is dropped. Notifications are dropped.
pub struct EventStream<'a> {
    rest: &'a str,
    data: String,
    /// The latest `id:` field read (fix 9157).
    id_buffer: String,
    /// The last event id, set from the buffer as each event is dispatched: what a reattachment sends as
    /// `Last-Event-ID`.
    last_event_id: String,
}

impl<'a> EventStream<'a> {
    pub fn new(body: &'a str) -> Self {
        Self { rest: body, data: String::new(), id_buffer: String::new(), last_event_id: String::new() }
    }

    /// The next answer to `id` or server request. One pass over the body: each line is read once.
    pub fn next(&mut self, id: u64) -> StreamEvent {
        loop {
            let end = self.rest.is_empty();
            let line = match self.rest.split_once('\n') {
                Some((line, rest)) => {
                    self.rest = rest;
                    line
                }
                None => std::mem::take(&mut self.rest),
            };
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if end || trimmed.is_empty() {
                self.last_event_id.clone_from(&self.id_buffer);
                if !self.data.is_empty() {
                    let event = std::mem::take(&mut self.data);
                    if let Ok(message) = serde_json::from_str::<Value>(&event) {
                        if answers(&message, id) {
                            return StreamEvent::Answer(message, event.into_bytes());
                        }
                        if message.get("method").is_some() && message.get("id").is_some() {
                            return StreamEvent::Request(message);
                        }
                    }
                }
                if end {
                    return StreamEvent::End;
                }
                continue;
            }
            if let Some(field) = trimmed.strip_prefix("data:") {
                if !self.data.is_empty() {
                    self.data.push('\n');
                }
                self.data.push_str(field.strip_prefix(' ').unwrap_or(field));
            } else if let Some(field) = id_field(trimmed) {
                field.clone_into(&mut self.id_buffer);
            }
        }
    }

    /// The stream's last event id, once an event that set one was dispatched (fix 9157).
    pub fn last_event_id(&self) -> Option<&str> {
        (!self.last_event_id.is_empty()).then_some(self.last_event_id.as_str())
    }
}

/// The value of an event-stream `id` field line, its one leading space dropped; a bare `id` line has the empty
/// value, which clears the id. A value holding a NUL is ignored, as the format says.
fn id_field(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("id")?;
    let value = if rest.is_empty() {
        rest
    } else {
        let value = rest.strip_prefix(':')?;
        value.strip_prefix(' ').unwrap_or(value)
    };
    (!value.contains('\0')).then_some(value)
}

/// Whether a `content_type` is an event stream.
pub fn is_event_stream(content_type: Option<&str>) -> bool {
    content_type.is_some_and(|value| value.trim_start().starts_with("text/event-stream"))
}

/// Reads one reply body until the response that answers `id`: a JSON body (a message or a batch, the first that
/// answers) or an event stream (notifications dropped). A request of the server's own, in a stream before the answer
/// or anywhere in a JSON body, refuses the read `ReplyFault::ServerAsked`. Returns the message and its own bytes
/// (the whole body for JSON); `Ok(None)` when nothing answers.
pub fn read_reply(
    content_type: Option<&str>,
    body: &[u8],
    id: u64,
    bounds: &ParseBounds,
) -> Result<Option<(Value, Vec<u8>)>, ReplyFault> {
    if body.len() > bounds.reply_bytes {
        return Err(ReplyFault::Unreadable);
    }
    if is_event_stream(content_type) {
        let text = std::str::from_utf8(body).map_err(|_| ReplyFault::Unreadable)?;
        let mut stream = EventStream::new(text);
        loop {
            match stream.next(id) {
                StreamEvent::Answer(message, bytes) => return Ok(Some((message, bytes))),
                StreamEvent::Request(_) => return Err(ReplyFault::ServerAsked),
                StreamEvent::End => return Ok(None),
            }
        }
    }
    let value: Value = serde_json::from_slice(body).map_err(|_| ReplyFault::Unreadable)?;
    let asks = |message: &Value| message.get("method").is_some() && message.get("id").is_some_and(|id| !id.is_null());
    if value.as_array().map_or(asks(&value), |batch| batch.iter().any(asks)) {
        return Err(ReplyFault::ServerAsked);
    }
    let found = match value {
        Value::Array(batch) => batch.into_iter().find(|message| answers(message, id)),
        message if answers(&message, id) => Some(message),
        _ => None,
    };
    Ok(found.map(|message| (message, body.to_vec())))
}

/// A response (not a request) carrying exactly this id.
pub fn answers(message: &Value, id: u64) -> bool {
    message.get("method").is_none()
        && message.get("id").and_then(Value::as_u64) == Some(id)
        && (message.get("result").is_some() || message.get("error").is_some())
}

/// A `tools/call` answer as the tool's reply: its result, or the JSON-RPC error it answered with; `None` when it
/// carries neither, which is an unreadable reply (`connector_reply_unreadable`).
pub fn tool_result(mut message: Value) -> Option<ToolReply> {
    if let Some(error) = message.get_mut("error") {
        return Some(ToolReply {
            content: Value::Array(Vec::new()),
            structured_content: None,
            is_error: true,
            rpc_error: Some(error.take()),
        });
    }
    let result = message.get_mut("result")?;
    Some(ToolReply {
        content: result.get_mut("content").map(Value::take).unwrap_or_else(|| Value::Array(Vec::new())),
        structured_content: result.get_mut("structuredContent").map(Value::take),
        is_error: result.get("isError").and_then(Value::as_bool) == Some(true),
        rpc_error: None,
    })
}

/// A 429 of either wire, a tool server's or a described API's (old `connector_call_host/sent.rs`, FIX 11025): the
/// server refused for its rate before any tool ran, and its wait is read from `Retry-After` (seconds or a date).
/// `None` for any other status.
pub fn rate_wait(status: u16, retry_after: Option<&str>, now_unix_secs: u64) -> Option<Option<u64>> {
    (status == 429).then(|| retry_after.and_then(|value| crate::http_call::retry_after_secs(value, now_unix_secs)))
}

/// What the status of an answer to a retried call says before its body is read: a 5xx may have acted
/// (`connector_server_error`, sent); any other status outside 2xx was not taken (`connector_answer_not_taken`, not
/// sent). `Ok` reads the body.
pub fn retry_status(status: u16) -> Result<(), (bool, &'static str)> {
    if (500..600).contains(&status) {
        return Err((true, "connector_server_error"));
    }
    if !(200..300).contains(&status) {
        return Err((false, "connector_answer_not_taken"));
    }
    Ok(())
}

/// The remote task a `tools/call` answer takes the call as (fix 7960): the task envelope, `result.task.taskId`,
/// with its polling hint in whole seconds rounded up. Only that one shape is read; no content string is scanned
/// for an id. Any other answer is the tool's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteTask {
    pub id: String,
    pub poll_after_secs: Option<u64>,
}

pub fn remote_task_from_result(message: &Value) -> Option<RemoteTask> {
    let task = message.get("result")?.get("task")?;
    let id = task.get("taskId")?.as_str()?;
    if id.is_empty() {
        return None;
    }
    let poll_after_secs = task.get("pollInterval").and_then(Value::as_u64).map(|millis| millis.div_ceil(POLL_INTERVAL_MILLIS_PER_SEC));
    Some(RemoteTask { id: id.to_owned(), poll_after_secs })
}

#[cfg(test)]
mod tests {

    /// A tool server's 429 keeps its wait as a described API's does; any other status has none.
    #[test]
    fn a_rate_refusal_of_either_wire_keeps_the_wait_its_retry_after_names() {
        assert_eq!(rate_wait(429, Some("30"), 0), Some(Some(30)));
        assert_eq!(rate_wait(429, None, 0), Some(None));
        assert_eq!(rate_wait(503, Some("30"), 0), None);
    }

    use super::*;
    use serde_json::json;

    fn read(content_type: Option<&str>, body: &[u8], id: u64) -> Result<Option<(Value, Vec<u8>)>, ReplyFault> {
        read_reply(content_type, body, id, &ParseBounds::default())
    }

    #[test]
    fn a_json_body_or_batch_answers_with_the_message_that_carries_the_id() {
        let body = br#"[{"jsonrpc":"2.0","method":"notifications/progress"},{"jsonrpc":"2.0","id":7,"result":{"content":[]}}]"#;
        let (message, bytes) = read(Some("application/json"), body, 7).unwrap().unwrap();
        assert_eq!(message["id"], 7);
        assert_eq!(bytes, body);
        assert_eq!(read(None, br#"{"jsonrpc":"2.0","id":8,"result":{}}"#, 7).unwrap(), None);
        assert_eq!(read(None, b"not json", 7), Err(ReplyFault::Unreadable));
        let small = ParseBounds { reply_bytes: 4, ..ParseBounds::default() };
        assert_eq!(read_reply(None, br#"{"id":7}"#, 7, &small), Err(ReplyFault::Unreadable));
    }

    /// A server's own request inside its reply refuses the read with a word of its own, in a stream before the
    /// answer and anywhere in a JSON body; nothing is answered for it and the read does not go on past it (the
    /// second reading, MED reply_wire.rs:143). A notification is still dropped.
    #[test]
    fn a_servers_own_request_inside_its_reply_refuses_the_read_and_a_notification_does_not() {
        let stream = "data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\n\
                      data: {\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"elicitation/create\"}\n\n\
                      data: {\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"content\":[]}}\n\n";
        assert_eq!(read(Some("text/event-stream"), stream.as_bytes(), 7), Err(ReplyFault::ServerAsked));
        let batch = br#"[{"jsonrpc":"2.0","id":7,"result":{"content":[]}},{"jsonrpc":"2.0","id":4,"method":"sampling/createMessage"}]"#;
        assert_eq!(read(Some("application/json"), batch, 7), Err(ReplyFault::ServerAsked));
        assert_eq!(read(None, br#"{"jsonrpc":"2.0","id":7,"method":"x","result":{}}"#, 7), Err(ReplyFault::ServerAsked));
        let told = br#"[{"jsonrpc":"2.0","method":"notifications/progress"},{"jsonrpc":"2.0","id":7,"result":{}}]"#;
        assert!(read(None, told, 7).unwrap().is_some(), "a notification is dropped and the answer read");
        let refusal = ReplyFault::ServerAsked.refusal(Refusal::new(crate::words::REPLY_UNREADABLE, "unreadable"));
        assert_eq!(refusal.word, crate::words::SERVER_ASKED);
    }

    /// Fixes 8227 and 9157: an event stream is read event by event, each event whole; requests come out,
    /// notifications and unparsed events are dropped; the last event id is the one of the last dispatched event.
    #[test]
    fn an_event_stream_answers_event_by_event_and_keeps_its_last_id() {
        let body = "id: e1\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\n\
                    data: {\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"elicitation/create\"}\n\n\
                    data: not json\n\n\
                    id: e4\r\ndata: {\"jsonrpc\":\"2.0\",\r\ndata: \"id\":7,\"result\":{\"content\":[]}}\r\n\r\n";
        let mut stream = EventStream::new(body);
        assert_eq!(stream.next(7), StreamEvent::Request(json!({"jsonrpc":"2.0","id":3,"method":"elicitation/create"})));
        assert_eq!(stream.last_event_id(), Some("e1"));
        match stream.next(7) {
            StreamEvent::Answer(message, bytes) => {
                assert_eq!(message["id"], 7);
                assert_eq!(bytes, b"{\"jsonrpc\":\"2.0\",\n\"id\":7,\"result\":{\"content\":[]}}");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(stream.last_event_id(), Some("e4"));
        assert_eq!(stream.next(7), StreamEvent::End);
        // An answer in a stream with no blank line after it still dispatches at the end.
        let (message, _) = read(Some(" text/event-stream; charset=utf-8"), b"data: {\"id\":1,\"result\":{}}", 1).unwrap().unwrap();
        assert_eq!(message["id"], 1);
        assert_eq!(id_field("id"), Some(""));
        assert_eq!(id_field("id: a\0b"), None);
        assert_eq!(id_field("identity: x"), None);
    }

    #[test]
    fn a_tool_answer_is_its_result_or_its_rpc_error() {
        let reply = tool_result(json!({"id":1,"result":{"content":[{"type":"text","text":"hi"}],"structuredContent":{"a":1},"isError":true}})).unwrap();
        assert!(reply.is_error && reply.rpc_error.is_none());
        assert_eq!(reply.structured_content, Some(json!({"a":1})));
        let error = tool_result(json!({"id":1,"error":{"code":-32602,"message":"bad"}})).unwrap();
        assert!(error.is_error && error.rpc_error == Some(json!({"code":-32602,"message":"bad"})));
        assert_eq!(tool_result(json!({"id":1})), None);
        assert_eq!(retry_status(502), Err((true, "connector_server_error")));
        assert_eq!(retry_status(409), Err((false, "connector_answer_not_taken")));
        assert_eq!(retry_status(200), Ok(()));
    }

    /// Fix 7960: only the task envelope with a non-empty id is a remote task; its hint is in whole seconds.
    #[test]
    fn only_the_task_envelope_names_a_remote_task() {
        assert_eq!(
            remote_task_from_result(&json!({"result":{"task":{"taskId":"t1","pollInterval":1500}}})),
            Some(RemoteTask { id: "t1".into(), poll_after_secs: Some(2) })
        );
        assert_eq!(remote_task_from_result(&json!({"result":{"task":{"taskId":""}}})), None);
        assert_eq!(remote_task_from_result(&json!({"result":{"content":[{"type":"text","text":"taskId t1"}]}})), None);
        assert_eq!(json_post_headers(Some("s1"))[2], (SESSION_HEADER, "s1".to_owned()));
        assert_eq!(json_post_headers(None).len(), 2);
    }
}
