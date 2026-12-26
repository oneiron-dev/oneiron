//! What every wire of this crate shares: a failure with a detail, the request's wire-neutral parameters as JSON, the
//! form a reply must have, the reading of a limit refusal (PORT of the old `crates/oneiron-model/src/llm/limit.rs`,
//! 316 lines) and the one assembly of a streamed answer (PORT of `crates/oneiron-model/src/llm/assembly.rs`, 366).
//! Moved here from the foot of the chat codec's module: one place, named for what it holds.

use crate::forms::{Failure, FailureClass, Finish, Message, ModelLimits, Part, ReasoningKind, ResponseFormat, Role, SlotRequest, SpentKind, StreamEvent, Terminal, Usage, WireResult};
use serde_json::Value;

mod event_data;
pub use event_data::{EventData, EventRecord};

/// Old `limit.rs` `stream_error_status`: the status an error inside an open stream stands for: its own numeric
/// `code` or `status`, else what its `type` or worded `code` names, else spent credit when its words say so, else a
/// server error.
pub fn stream_error_status(body: &Value) -> u16 {
    let error = body.get("error").unwrap_or(body);
    let numeric = ["code", "status"].into_iter().find_map(|key| {
        let value = error.get(key)?;
        let status = value.as_u64().or_else(|| value.as_str()?.trim().parse().ok())?;
        u16::try_from(status).ok().filter(|status| (400..=599).contains(status))
    });
    let named = ["type", "code"].into_iter().find_map(|key| match error.get(key)?.as_str()? {
        "invalid_request_error" | "not_found_error" => Some(400),
        "authentication_error" => Some(401),
        "billing_error" => Some(402),
        "permission_error" => Some(403),
        "rate_limit_error" => Some(429),
        _ => None,
    });
    numeric.or(named).unwrap_or_else(|| if reads_as(body, &CREDIT_WORDS) { 402 } else { 500 })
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

/// The spellings of an output cap a caller may write (old `LIMIT_KEYS`).
const OUTPUT_CAP_KEYS: [&str; 3] = ["max_tokens", "max_completion_tokens", "max_output_tokens"];

/// Old `OutputCap::apply` (`crates/oneiron-server/src/models/output_cap.rs`), for every codec: every spelling of
/// the output cap leaves the body, read or not (an endpoint that reads a spelling left behind would generate past
/// the ceiling); the tightest one asked, else `fallback`, is held to the ceiling of the offer's model and written
/// once as `field`, the name the endpoint reads. The old ceiling was the provider row's configured one
/// (`provider_max_output_tokens`), sent also when nothing was asked; the model's own maximum holds beside it, and
/// the lower of the two is the ceiling. Codecs that overlay raw provider options call
/// [`apply_output_cap_with_options`] so a same-name raw option cannot overwrite a stricter caller
/// cap before the tightest limit is taken.
pub fn apply_output_cap(
    body: &mut serde_json::Map<String, Value>,
    field: &str,
    limits: &ModelLimits,
    fallback: Option<u64>,
) {
    apply_output_cap_with_options(body, std::iter::empty(), field, limits, fallback);
}

fn is_output_cap_key(key: &str, field: &str) -> bool {
    OUTPUT_CAP_KEYS.contains(&key) || key == field
}

fn tighten_asked(asked: &mut Option<u64>, value: &Value) {
    if let Some(limit) = token_count(value) {
        *asked = Some(asked.map_or(limit, |seen| seen.min(limit)));
    }
}

/// Overlay raw provider `options` onto `body` and apply the output cap in one pass so a same-name
/// raw option cannot raise or erase a stricter caller output cap before the tightest limit is
/// chosen. Non-cap options overlay `body` as before; every spelling of the cap in
/// `OUTPUT_CAP_KEYS` and `field` from both `body` and `options` is folded into the minimum and
/// stripped before writing the resulting cap once under `field`.
pub fn apply_output_cap_with_options<I>(
    body: &mut serde_json::Map<String, Value>,
    options: I,
    field: &str,
    limits: &ModelLimits,
    fallback: Option<u64>,
) where
    I: IntoIterator<Item = (String, Value)>,
{
    // No ceiling is stated by 0 (no row, or the row names none) and by the largest number.
    let stated = |ceiling: u64| Some(ceiling).filter(|ceiling| (1..u64::MAX).contains(ceiling));
    let of_provider = stated(limits.provider_max_output_tokens);
    let ceiling = match (stated(limits.max_output_tokens), of_provider) {
        (Some(model), Some(provider)) => Some(model.min(provider)),
        (model, provider) => model.or(provider),
    };
    let mut asked: Option<u64> = None;
    for key in OUTPUT_CAP_KEYS.into_iter().chain([field]) {
        if let Some(value) = body.remove(key) {
            tighten_asked(&mut asked, &value);
        }
    }
    for (key, value) in options {
        if is_output_cap_key(&key, field) {
            tighten_asked(&mut asked, &value);
        } else {
            body.insert(key, value);
        }
    }
    // Old `models/output_cap.rs` `apply`: with no ask the provider's ceiling is sent, and the
    // wire's fallback only where the provider states none (a row's 64000 is not cut at the
    // Setting's 4096); each held to the ceiling.
    if let Some(limit) = asked.or(of_provider).or(fallback) {
        let clamped = ceiling.map_or(limit, |ceiling| limit.min(ceiling));
        body.insert(field.to_owned(), clamped.into());
    }
}

/// Old `token_count`: a limit however the caller wrote the number (`4096`, `4096.0`, `"4096"`); a fraction allows
/// its whole tokens.
fn token_count(value: &Value) -> Option<u64> {
    let number = match value {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => text.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    (number.is_finite() && number >= 0.0).then_some(number as u64)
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
    let (header_wait, header_moments) = header_resets(headers);
    let retry_after_secs = retry_after_seconds(headers, body).or(header_wait);
    // The headers' moments are the provider's own word and stand first; the dates of the body's prose follow (its
    // scan stops at four); a moment both name stands once; the list keeps the port's bound.
    let mut resets_at: Vec<u64> = Vec::new();
    for moment in header_moments.into_iter().chain(reset_times(body)) {
        if !resets_at.contains(&moment) && resets_at.len() < crate::forms::RESETS_MAX {
            resets_at.push(moment);
        }
    }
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

/// What a refusal's limit headers name beside `Retry-After` (the core hands on every header whose name holds
/// `ratelimit`): a wait in seconds, and moments as Unix seconds. Each protocol as its provider documents it: the
/// Messages protocol's `anthropic-ratelimit-<limit>-reset` is an RFC 3339 moment; the chat protocol's
/// `x-ratelimit-reset-<limit>` is a duration (`6m0s`, `350ms`); a bare `x-ratelimit-reset` is a number. A number
/// is Unix milliseconds or Unix seconds (a moment) or, when small, a wait in seconds. A limit whose `remaining`
/// header says more than 0 did not refuse: its reset is skipped. The wait is the longest of the limits read.
fn header_resets(headers: &[(String, String)]) -> (Option<u64>, Vec<u64>) {
    let value_of = |name: &str| headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.trim());
    let (mut wait, mut moments) = (None::<u64>, Vec::new());
    for (key, value) in headers {
        let (key, value) = (key.to_ascii_lowercase(), value.trim());
        let remaining = if let Some(limit) = key.strip_prefix("anthropic-ratelimit-").and_then(|rest| rest.strip_suffix("-reset")) {
            format!("anthropic-ratelimit-{limit}-remaining")
        } else if let Some(limit) = key.strip_prefix("x-ratelimit-reset-") {
            format!("x-ratelimit-remaining-{limit}")
        } else if key == "x-ratelimit-reset" {
            "x-ratelimit-remaining".to_owned()
        } else {
            continue;
        };
        if value_of(&remaining).and_then(|left| left.parse::<f64>().ok()).is_some_and(|left| left > 0.0) {
            continue;
        }
        if let Some((moment, _)) = iso_time_at(value.as_bytes()).filter(|(_, len)| *len == value.len()) {
            moments.push(moment);
        } else if let Ok(number) = value.parse::<u64>() {
            match number {
                millis if millis >= 1_000_000_000_000 => moments.push(millis / 1000),
                seconds if seconds >= 1_000_000_000 => moments.push(seconds),
                seconds => wait = wait.max(Some(seconds)),
            }
        } else if let Some(seconds) = duration_seconds(value) {
            wait = wait.max(Some(seconds));
        }
    }
    (wait, moments)
}

/// A duration as the chat protocol's limit headers write one (`1h2m3s`, `6m0s`, `8.64s`, `350ms`): its seconds,
/// rounded up. At most four terms, one of each unit's size.
fn duration_seconds(text: &str) -> Option<u64> {
    let (mut rest, mut millis, mut terms) = (text, 0f64, 0);
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).filter(|at| *at > 0)?;
        let number: f64 = rest[..digits].parse().ok()?;
        let (unit, scale) = [("ms", 1.0), ("h", 3_600_000.0), ("m", 60_000.0), ("s", 1000.0)].into_iter().find(|(unit, _)| rest[digits..].starts_with(unit))?;
        millis += number * scale;
        rest = &rest[digits + unit.len()..];
        terms += 1;
        if terms > 4 {
            return None;
        }
    }
    (terms > 0 && millis.is_finite()).then(|| (millis / 1000.0).ceil() as u64)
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

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 0,
    }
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
    if !(1..=days_in_month(year, month)).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let local = days_from_civil(i64::from(year), month, day) * 86_400 + i64::from(hour * 3600 + minute * 60 + second);
    Some((u64::try_from(local - offset).ok()?, at))
}

/// Days since 1970-01-01 of a proleptic Gregorian date: the algorithm `days_from_civil` of the public paper
/// "chrono-Compatible Low-Level Date Algorithms".
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * i64::from((month + 9) % 12) + 2) / 5 + i64::from(day) - 1;
    era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year - 719_468
}

// ---------------------------------------------------------------------------------------------------------------
// The one assembly of a streamed answer every stream codec writes through: PORT of the old
// `crates/oneiron-model/src/llm/assembly.rs` `StreamAssembly`. Tool JSON is read only when its part closes.
// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Pending {
    Text { text: String, signature: Option<String> },
    Reasoning { text: String, signature: Option<String>, kind: ReasoningKind, data: Option<String> },
    Tool { call_id: String, name: String, json: String, signature: Option<String> },
}

/// Old `StreamAssembly`: the parts open and closed by id, in the order they opened, and whether the answer ended.
#[derive(Clone, Debug, Default)]
pub struct Assembly {
    pending: std::collections::BTreeMap<String, Pending>,
    completed: std::collections::BTreeMap<String, Part>,
    order: Vec<String>,
    done: bool,
}

impl Assembly {
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// A part id opens once.
    fn start(&mut self, id: &str, part: Pending) -> WireResult<()> {
        if self.done || self.pending.contains_key(id) || self.completed.contains_key(id) {
            return Err(fail(FailureClass::InvalidRequest, "part id"));
        }
        self.order.push(id.to_owned());
        self.pending.insert(id.to_owned(), part);
        Ok(())
    }

    /// Old `text_with_signature`.
    pub fn text(&mut self, id: &str, text: &str, signature: Option<String>) -> WireResult<Vec<StreamEvent>> {
        let mut events = Vec::new();
        if !self.pending.contains_key(id) {
            self.start(id, Pending::Text { text: String::new(), signature: None })?;
            events.push(StreamEvent::TextStart { part_id: id.into() });
        }
        let Some(Pending::Text { text: value, signature: stored }) = self.pending.get_mut(id) else { return Err(fail(FailureClass::InvalidRequest, "part kind")) };
        if signature.is_some() {
            *stored = signature;
        }
        if !text.is_empty() {
            value.push_str(text);
            events.push(StreamEvent::TextDelta { part_id: id.into(), text: text.into() });
        }
        Ok(events)
    }

    /// Old `reasoning_with_kind`: a part's kind and data do not change once it opened.
    pub fn reasoning(&mut self, id: &str, text: &str, signature: Option<String>, kind: ReasoningKind, data: Option<String>) -> WireResult<Vec<StreamEvent>> {
        let mut events = Vec::new();
        if !self.pending.contains_key(id) {
            self.start(id, Pending::Reasoning { text: String::new(), signature: signature.clone(), kind, data: data.clone() })?;
            events.push(StreamEvent::ReasoningStart { part_id: id.into(), signature: signature.clone(), kind, data: data.clone() });
        }
        let Some(Pending::Reasoning { text: value, signature: stored, kind: stored_kind, data: stored_data }) = self.pending.get_mut(id) else { return Err(fail(FailureClass::InvalidRequest, "part kind")) };
        if *stored_kind != kind || *stored_data != data {
            return Err(fail(FailureClass::InvalidRequest, "part kind"));
        }
        if signature.is_some() {
            *stored = signature;
        }
        if !text.is_empty() {
            value.push_str(text);
            events.push(StreamEvent::ReasoningDelta { part_id: id.into(), text: text.into() });
        }
        Ok(events)
    }

    /// Old `tool_with_signature`: a fragment of the call's JSON input.
    pub fn tool(&mut self, id: &str, call_id: &str, name: &str, fragment: &str, signature: Option<String>) -> WireResult<Vec<StreamEvent>> {
        let mut events = Vec::new();
        if !self.pending.contains_key(id) {
            self.start(id, Pending::Tool { call_id: call_id.into(), name: name.into(), json: String::new(), signature: None })?;
            events.push(StreamEvent::ToolCallStart { part_id: id.into(), call_id: call_id.into(), name: name.into() });
        }
        let Some(Pending::Tool { call_id: opened_id, name: opened_name, json, signature: stored }) = self.pending.get_mut(id) else { return Err(fail(FailureClass::InvalidRequest, "part kind")) };
        // A call's id and name do not change once its part opened (the old check): a fragment under another is
        // refused, never appended to the call that opened.
        if opened_id != call_id || opened_name != name {
            return Err(fail(FailureClass::InvalidRequest, "tool identity"));
        }
        if signature.is_some() {
            *stored = signature;
        }
        if !fragment.is_empty() {
            json.push_str(fragment);
            events.push(StreamEvent::ToolCallDelta { part_id: id.into(), input_fragment: fragment.into() });
        }
        Ok(events)
    }

    /// Old `end`: the part closes; a tool's JSON must read (an empty one is `{}`).
    pub fn end(&mut self, id: &str) -> WireResult<StreamEvent> {
        let part = self.pending.remove(id).ok_or_else(|| fail(FailureClass::InvalidRequest, "part id"))?;
        let (part, event) = match part {
            Pending::Text { text, signature } => (Part::Text { text, signature: signature.clone() }, StreamEvent::TextEnd { part_id: id.into(), signature }),
            Pending::Reasoning { text, signature, kind, data } => (Part::Reasoning { text, signature: signature.clone(), kind, data }, StreamEvent::ReasoningEnd { part_id: id.into(), signature }),
            Pending::Tool { call_id, name, json, signature } => {
                let input = if json.trim().is_empty() { "{}".to_owned() } else { serde_json::from_str::<Value>(&json).map_err(|_| fail(FailureClass::InvalidRequest, "tool input"))?.to_string() };
                (Part::ToolCall { call_id: call_id.clone(), name: name.clone(), input: input.clone(), signature: signature.clone() }, StreamEvent::ToolCallEnd { part_id: id.into(), call_id, name, input, signature })
            }
        };
        self.completed.insert(id.to_owned(), part);
        Ok(event)
    }

    fn content(&self) -> Vec<Part> {
        self.order.iter().filter_map(|id| self.completed.get(id).cloned()).collect()
    }

    /// Old `finish`: every open part closes in order; an answer of no words is `empty` (`content_filtered` when the
    /// provider said so); else one `Done`.
    pub fn finish(&mut self, usage: Option<Usage>, finish: Finish) -> WireResult<Vec<StreamEvent>> {
        if self.done {
            return Ok(Vec::new());
        }
        let mut events = Vec::new();
        for id in self.order.clone() {
            if self.pending.contains_key(&id) {
                events.push(self.end(&id)?);
            }
        }
        let parts = self.content();
        let blank = parts.iter().all(|part| match part {
            Part::Text { text, signature } => text.is_empty() && signature.is_none(),
            Part::Reasoning { text, signature, data, .. } => text.is_empty() && signature.is_none() && data.is_none(),
            _ => false,
        });
        if blank {
            return Err(Failure::of(if finish == Finish::ContentFiltered { FailureClass::ContentFiltered } else { FailureClass::Empty }));
        }
        self.done = true;
        events.push(StreamEvent::Done { message: Message { role: Role::Assistant, parts }, terminal: Terminal { finish, usage, model_answered: None, partial: None } });
        Ok(events)
    }

    /// Old `abort`: open words close, an open tool is never promoted into executable content; `Cancelled`.
    pub fn abort(&mut self, usage: Usage) -> Vec<StreamEvent> {
        if self.done {
            return Vec::new();
        }
        let mut events = Vec::new();
        for id in self.order.clone() {
            if matches!(self.pending.get(&id), Some(Pending::Text { .. } | Pending::Reasoning { .. }))
                && let Ok(event) = self.end(&id)
            {
                events.push(event);
            }
        }
        self.pending.clear();
        self.done = true;
        events.push(StreamEvent::Done { message: Message { role: Role::Assistant, parts: self.content() }, terminal: Terminal { finish: Finish::Cancelled, usage: Some(usage), model_answered: None, partial: None } });
        events
    }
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

    #[test]
    fn reset_dates_must_exist_in_the_gregorian_calendar() {
        for (date, valid) in [
            ("2027-02-30T00:00Z", false),
            ("2027-02-29T00:00Z", false),
            ("2027-04-31T00:00Z", false),
            ("2100-02-29T00:00Z", false),
            ("2000-02-29T00:00Z", true),
            ("2028-02-29T00:00Z", true),
            ("2027-02-28T00:00Z", true),
            ("2027-04-30T00:00Z", true),
            ("2027-05-31T00:00Z", true),
        ] {
            let failure = limit_failure(429, &[], &json!({ "error": { "message": date } }));
            assert_eq!(!failure.resets_at.is_empty(), valid, "{date}");
        }
    }

    /// Gate sentence 4, "a 429 with a reset": the reset a provider names in its HEADERS is read, a wait apart from a
    /// moment, and only for a limit that is spent.
    #[test]
    fn a_reset_named_in_the_providers_headers_is_read_a_wait_apart_from_a_moment() {
        let h = |rows: &[(&str, &str)]| rows.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect::<Vec<_>>();
        // The Messages protocol: an RFC 3339 moment for each limit; only the spent limit's is the reset.
        let messages = limit_failure(
            429,
            &h(&[("anthropic-ratelimit-requests-remaining", "12"), ("anthropic-ratelimit-requests-reset", "2026-10-19T00:05:00Z"), ("anthropic-ratelimit-tokens-remaining", "0"), ("anthropic-ratelimit-tokens-reset", "2026-10-19T00:00:00Z")]),
            &json!({}),
        );
        assert_eq!((messages.class, messages.retry_after_secs, messages.resets_at), (FailureClass::RateLimited, None, vec![1_792_368_000]));
        // The chat completions protocol: a wait as a duration; the longest wait of the spent limits, rounded up.
        let chat = limit_failure(429, &h(&[("x-ratelimit-remaining-requests", "0"), ("x-ratelimit-reset-requests", "350ms"), ("x-ratelimit-remaining-tokens", "0"), ("x-ratelimit-reset-tokens", "6m0s")]), &json!({}));
        assert_eq!((chat.retry_after_secs, chat.resets_at.len()), (Some(360), 0));
        assert_eq!(limit_failure(429, &h(&[("x-ratelimit-reset-requests", "350ms")]), &json!({})).retry_after_secs, Some(1));
        // `Retry-After` in seconds still stands first.
        assert_eq!(limit_failure(429, &h(&[("retry-after", "7"), ("x-ratelimit-reset-requests", "1h0m0s")]), &json!({})).retry_after_secs, Some(7));
        // A bare number: Unix milliseconds or seconds are a moment, a small number is a wait in seconds.
        assert_eq!(limit_failure(429, &h(&[("x-ratelimit-reset", "1792368000000")]), &json!({})).resets_at, vec![1_792_368_000]);
        assert_eq!(limit_failure(429, &h(&[("x-ratelimit-reset", "1792368000")]), &json!({})).resets_at, vec![1_792_368_000]);
        assert_eq!(limit_failure(429, &h(&[("X-RateLimit-Reset", "30")]), &json!({})).retry_after_secs, Some(30));
        // A long wait a header names is a spent window, as a long `Retry-After` is.
        assert_eq!(limit_failure(429, &h(&[("x-ratelimit-reset-tokens", "2h0m0s")]), &json!({})).spent, Some(SpentKind::Window));
        // What reads as neither, and a header that is no reset, name nothing.
        let none = limit_failure(429, &h(&[("x-ratelimit-reset-requests", "soon"), ("x-ratelimit-limit-requests", "500"), ("x-ratelimit-reset-tokens", "5x")]), &json!({}));
        assert_eq!((none.retry_after_secs, none.resets_at.len()), (None, 0));
    }

    /// Old `StreamAssembly::tool_with_signature`: a tool call's id and name do not change once its part opened; a
    /// fragment under another id or name is refused, never appended to the call that opened.
    #[test]
    fn a_tool_calls_id_and_name_do_not_change_once_its_part_opened() {
        let mut assembly = Assembly::default();
        assembly.tool("tool-0", "call-1", "look", "{", None).expect("opens");
        assert!(assembly.tool("tool-0", "call-1", "look", "}", None).is_ok());
        assert_eq!(assembly.tool("tool-0", "call-2", "look", "", None).unwrap_err().class, FailureClass::InvalidRequest);
        assert_eq!(assembly.tool("tool-0", "call-1", "erase", "", None).unwrap_err().class, FailureClass::InvalidRequest);
        // Through the chat reader: a second fragment that names another function ends the stream as unreadable.
        let mut stream = crate::chat::ChatStream::new();
        let chunk = |name: &str, arguments: &str| json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [{ "index": 0, "id": "call-1", "function": { "name": name, "arguments": arguments } }] } }] });
        stream.push_chunk(chunk("look", "{")).expect("opens");
        assert_eq!(stream.push_chunk(chunk("erase", "}")).unwrap_err().class, FailureClass::InvalidRequest);
    }
}
