//! The chat completions codec. COPY of `crates/oneiron-llm/src/openai_compat/wire.rs` (583), `openai_compat/stream.rs`
//! (263) and `openai_compat/options.rs` (84). Values in, values out.
#![allow(unused_variables, dead_code)] // The bodies are `todo!()` until the codec builder fills them; this line goes then.

use crate::forms::{Failure, FailureClass, ModelLimits, ResponseFormat, SlotRequest, Served, SpentKind, StreamEvent, Usage, WireReply, WireRequest, WireResult};
use serde_json::Value;

/// The path of a chat request after the route's base path (old `backend.rs` `DEFAULT_CHAT_ENDPOINT_PATH`).
pub const PATH: &str = "/chat/completions";

/// Old `options.rs` `OpenAiProviderOptions`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatOptions {
    pub fields: std::collections::BTreeMap<String, Value>,
    pub reasoning: Option<ReasoningOptions>,
}

/// Old `options.rs` `OpenAiReasoningOptions`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReasoningOptions {
    pub effort: Option<String>,
}

impl ChatOptions {
    pub const NAMESPACE: &'static str = "openai";
    /// Old `from_request` and `from_namespaced_value`.
    pub fn from_request(request: &SlotRequest) -> WireResult<ChatOptions> {
        todo!("from crates/oneiron-llm/src/openai_compat/options.rs")
    }
    /// Old `to_wire_fields`.
    pub fn to_wire_fields(&self) -> std::collections::BTreeMap<String, Value> {
        todo!("from crates/oneiron-llm/src/openai_compat/options.rs")
    }
    /// Old `requires_reasoning`.
    pub fn requires_reasoning(&self) -> bool {
        todo!("from crates/oneiron-llm/src/openai_compat/options.rs")
    }
}

/// Old `build_openai_chat_request`.
pub fn build_request(request: &SlotRequest, limits: &ModelLimits, stream: bool) -> WireResult<WireRequest> {
    todo!("from crates/oneiron-llm/src/openai_compat/wire.rs")
}

/// Old `parse_openai_chat_response`. `refusal_message_max_bytes` is the Setting
/// `wire_chat.refusal_message_max_bytes` (old `MAX_REFUSAL_MESSAGE_BYTES`).
pub fn parse_response(body: &Value, refusal_message_max_bytes: usize) -> WireResult<Served> {
    todo!("from crates/oneiron-llm/src/openai_compat/wire.rs")
}

/// Old `openai_audio_format`.
pub fn audio_format(media_type: &str) -> Option<&'static str> {
    todo!("from crates/oneiron-llm/src/openai_compat/wire.rs")
}

/// Old `parse_openai_usage`.
pub fn parse_usage(usage: &Value) -> Usage {
    todo!("from crates/oneiron-llm/src/openai_compat/wire.rs")
}

/// Old `classify_openai_status`: the Responses and embeddings codecs and the hosted wires name it too.
pub fn classify_status(reply: WireReply<'_>) -> Failure {
    todo!("from crates/oneiron-llm/src/openai_compat/wire.rs")
}

/// Old `stream.rs` `OpenAiCompatStreamAccumulator`.
#[derive(Debug, Default)]
pub struct ChatStream {
    events: Vec<StreamEvent>,
}

impl ChatStream {
    pub fn new() -> ChatStream {
        ChatStream::default()
    }
    /// Old `push_chunk`.
    pub fn push_chunk(&mut self, chunk: Value) -> WireResult<Vec<StreamEvent>> {
        todo!("from crates/oneiron-llm/src/openai_compat/stream.rs")
    }
    /// Old `finish_eof`.
    pub fn finish_eof(&mut self) -> WireResult<Vec<StreamEvent>> {
        todo!("from crates/oneiron-llm/src/openai_compat/stream.rs")
    }
    /// Old `abort_with_usage`.
    pub fn abort_with_usage(&mut self, usage: Usage) -> Vec<StreamEvent> {
        todo!("from crates/oneiron-llm/src/openai_compat/stream.rs")
    }
}

// ---------------------------------------------------------------------------------------------------------------
// What every wire of this crate shares: a failure with a detail, the request's wire-neutral parameters as JSON, the
// form a reply must have, and the reading of a limit refusal (PORT of `crates/oneiron-model/src/llm/limit.rs`, 316).
// ---------------------------------------------------------------------------------------------------------------

/// A failure of `class` whose detail is `detail`.
pub fn fail(class: FailureClass, detail: &str) -> Failure {
    Failure { detail: detail.to_owned(), ..Failure::of(class) }
}

/// The request's parameters as wire fields (old `wire_params`), each value read as JSON, but the keys in `skip`.
pub fn wire_params(request: &SlotRequest, skip: &[&str]) -> WireResult<serde_json::Map<String, Value>> {
    let mut fields = serde_json::Map::new();
    for (key, text) in request.params.iter().filter(|(key, _)| !skip.contains(&key.as_str())) {
        let value = serde_json::from_str(text).map_err(|_| fail(FailureClass::InvalidRequest, key))?;
        fields.insert(key.clone(), value);
    }
    Ok(fields)
}

/// The form a reply must have: the request's schema (old `envelope.response_format`), plain text when none.
pub fn response_format(request: &SlotRequest) -> WireResult<ResponseFormat> {
    match &request.schema {
        None => Ok(ResponseFormat::Text),
        Some(schema) => {
            serde_json::from_str::<Value>(schema).map_err(|_| fail(FailureClass::InvalidRequest, "schema"))?;
            Ok(ResponseFormat::JsonSchema { name: "response".into(), schema: schema.clone() })
        }
    }
}

/// The words of a spent quota or a rate limit; a bare "exhausted" is not one (old `LIMIT_WORDS`).
const LIMIT_WORDS: [&str; 9] = ["rate_limit", "rate limit", "usage limit", "quota", "resource_exhausted", "too many requests", "limit reached", "cooling down", "cooldown"];
/// The words of spent prepaid credit (old `CREDIT_WORDS`).
const CREDIT_WORDS: [&str; 9] = ["insufficient_quota", "insufficient quota", "credit balance", "insufficient_credits", "insufficient credits", "out of credits", "billing", "payment required", "top up"];
/// The words of a spent usage window (old `WINDOW_WORDS`).
const WINDOW_WORDS: [&str; 6] = ["usage limit", "usage_limit", "weekly", "daily limit", "monthly", "limit resets"];
/// A wait this long or longer is a spent window, not a rate limit (old `WINDOW_WAIT_SECS`).
const WINDOW_WAIT_SECS: u64 = 15 * 60;
/// The most reset times one refusal contributes (old `MAX_RESET_TIMES`): the ceiling of the scan of the body.
const MAX_RESET_TIMES: usize = 4;

/// Old `is_limit_status`: any 429 or 402, a 400 whose body reads as spent credit, a 403 or a 5xx whose body reads
/// as a limit.
pub fn is_limit_status(status: u16, body: &Value) -> bool {
    status == 429 || status == 402 || (status == 400 && reads_as(body, &CREDIT_WORDS)) || ((status == 403 || status >= 500) && reads_as(body, &LIMIT_WORDS))
}

/// Old `limit_refusal` (OF-305): a 402 or credit words is spent credit, window words or a long wait a spent
/// window, any other a rate limit; with the waits the answer names.
pub fn limit_failure(status: u16, headers: &[(String, String)], body: &Value) -> Failure {
    let retry_after_secs = retry_after_seconds(headers, body);
    let resets_at = reset_times(body);
    let spent = if status == 402 || reads_as(body, &CREDIT_WORDS) {
        Some(SpentKind::Credit)
    } else if reads_as(body, &WINDOW_WORDS) || retry_after_secs.is_some_and(|seconds| seconds >= WINDOW_WAIT_SECS) {
        Some(SpentKind::Window)
    } else {
        None
    };
    let class = if spent.is_some() { FailureClass::QuotaSpent } else { FailureClass::RateLimited };
    Failure { class, retry_after_secs, resets_at, spent, detail: String::new() }
}

/// Old `reads_as`: the error's type, code, status or message names one of `words`; a bare string is its message.
fn reads_as(body: &Value, words: &[&str]) -> bool {
    let error = body.get("error").unwrap_or(body);
    let texts: Vec<&str> = match error {
        Value::String(message) => vec![message.as_str()],
        Value::Object(fields) => ["type", "code", "status", "message"].into_iter().filter_map(|key| fields.get(key).and_then(Value::as_str)).collect(),
        _ => Vec::new(),
    };
    texts.into_iter().any(|text| {
        let text = text.to_ascii_lowercase();
        words.iter().any(|word| text.contains(word))
    })
}

/// Old `retry_after_seconds`: a positive `reset_seconds` of the body, else a `Retry-After` header in seconds, else
/// the error's `retry_after`.
fn retry_after_seconds(headers: &[(String, String)], body: &Value) -> Option<u64> {
    let error = body.get("error");
    let field = |key: &str| error.and_then(|error| error.get(key)).or_else(|| body.get(key)).and_then(Value::as_u64);
    field("reset_seconds")
        .filter(|seconds| *seconds > 0)
        .or_else(|| headers.iter().find(|(key, _)| key.eq_ignore_ascii_case("retry-after")).and_then(|(_, value)| value.trim().parse::<u64>().ok()))
        .or_else(|| error.and_then(|error| error.get("retry_after")).and_then(Value::as_u64))
}

/// Old `reset_times`: each ISO-8601 time with a zone the body names, as Unix seconds in order, at most
/// [`MAX_RESET_TIMES`]. One pass: each start reads at most one time of bounded length.
fn reset_times(body: &Value) -> Vec<u64> {
    let text = body.to_string();
    let bytes = text.as_bytes();
    let (mut times, mut at) = (Vec::new(), 0);
    while at < bytes.len() && times.len() < MAX_RESET_TIMES {
        // A time starts at a number's first digit, never inside a longer one.
        let starts = at == 0 || !bytes[at - 1].is_ascii_digit();
        match iso_time_at(&bytes[at..]).filter(|_| starts) {
            Some((seconds, len)) => {
                times.push(seconds);
                at += len;
            }
            None => at += 1,
        }
    }
    times
}

/// Old `iso_time_at`: `YYYY-MM-DD(T| )HH:MM[:SS[.frac]](Z|±HH[:]MM)`: its Unix seconds and its length; a time
/// before 1970 is not a reset.
fn iso_time_at(bytes: &[u8]) -> Option<(u64, usize)> {
    let mut at = 0;
    let digits = |at: &mut usize, count: usize| -> Option<u32> {
        let run = bytes.get(*at..*at + count)?;
        run.iter().all(u8::is_ascii_digit).then(|| {
            *at += count;
            run.iter().fold(0, |value, digit| value * 10 + u32::from(digit - b'0'))
        })
    };
    let byte = |at: &mut usize, want: u8| (bytes.get(*at) == Some(&want)).then(|| *at += 1);
    let year = digits(&mut at, 4)?;
    byte(&mut at, b'-')?;
    let month = digits(&mut at, 2)?;
    byte(&mut at, b'-')?;
    let day = digits(&mut at, 2)?;
    byte(&mut at, b'T').or_else(|| byte(&mut at, b' '))?;
    let hour = digits(&mut at, 2)?;
    byte(&mut at, b':')?;
    let minute = digits(&mut at, 2)?;
    let mut second = 0;
    if byte(&mut at, b':').is_some() {
        second = digits(&mut at, 2)?;
        if byte(&mut at, b'.').is_some() {
            digits(&mut at, 1)?;
            while digits(&mut at, 1).is_some() {}
        }
    }
    let sign = *bytes.get(at)?;
    at += 1;
    let offset = match sign {
        b'Z' => 0,
        b'+' | b'-' => {
            let hours = digits(&mut at, 2)?;
            let _ = byte(&mut at, b':');
            let minutes = digits(&mut at, 2)?;
            if hours > 23 || minutes > 59 {
                return None;
            }
            let seconds = i64::from(hours * 3600 + minutes * 60);
            if sign == b'+' { seconds } else { -seconds }
        }
        _ => return None,
    };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let local = days_from_civil(i64::from(year), month, day) * 86_400 + i64::from(hour * 3600 + minute * 60 + second);
    Some((u64::try_from(local - offset).ok()?, at))
}

/// Days since 1970-01-01 of a proleptic Gregorian date (H. Hinnant's `days_from_civil`).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * i64::from((month + 9) % 12) + 2) / 5 + i64::from(day) - 1;
    era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year - 719_468
}

#[cfg(test)]
mod limit_tests {
    use super::*;
    use serde_json::json;

    /// Old `limit.rs` (OF-305): credit, window and rate limit apart, with the waits and resets the answer names.
    #[test]
    fn a_limit_refusal_is_classed_by_its_kind() {
        let spent = limit_failure(402, &[], &json!({}));
        assert_eq!((spent.class, spent.spent), (FailureClass::QuotaSpent, Some(SpentKind::Credit)));
        let window = limit_failure(429, &[("retry-after".into(), "3600".into())], &json!({}));
        assert_eq!((window.class, window.spent, window.retry_after_secs), (FailureClass::QuotaSpent, Some(SpentKind::Window), Some(3600)));
        let rate = limit_failure(429, &[], &json!({ "error": { "message": "resets at 2026-10-19T00:00:00Z" } }));
        assert_eq!((rate.class, rate.resets_at), (FailureClass::RateLimited, vec![1_792_368_000]));
        assert!(!is_limit_status(400, &json!({ "error": { "message": "rate limit" } })));
        assert!(is_limit_status(503, &json!({ "error": { "message": "quota" } })));
        assert!(!is_limit_status(503, &json!({ "error": { "message": "resource exhausted: out of memory" } })));
    }

    /// The scan of a body for reset times stops at its ceiling.
    #[test]
    fn the_reset_scan_stops_at_its_ceiling() {
        let many = (0..10).map(|_| "2026-10-19T00:00:00Z").collect::<Vec<_>>().join(" ");
        assert_eq!(reset_times(&json!(many)).len(), MAX_RESET_TIMES);
    }
}
