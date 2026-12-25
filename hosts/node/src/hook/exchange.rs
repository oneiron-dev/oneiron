//! The public subset shared by Claude Stop and the Antigravity adapter. Never keep
//! a transcript row or the hook object itself, even when it has no recognized fields.
use super::closing::{Broken, CarriedStretch, NO_WORDS, Transcript};
use super::live_import::SessionLog;
use super::resumed::OpenMark;
use super::turn_walk::{self, InputRow, TranscriptInput, TranscriptScan};
use super::{ASKED, Handed, Hook, completion_text, flat, one_line, session_of};
use pack_source_import::history::claude_code;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

pub(super) const HEADER: &str = "[oneiron.exchange/1]";

enum Part {
    Text(String),
    Call {
        id: String,
        name: String,
        input: String,
    },
    /// `id` is the call it answers, among the turn's calls; none where what it answers is not known.
    Result {
        id: Option<String>,
        content: String,
    },
    Image(String),
}

/// A classified user ask row from a harness transcript: typed words (after undoing any known
/// harness wrapper in the reader) and/or image references.
struct ParsedUserAsk {
    asked: Option<String>,
    image_only: bool,
    images: Vec<String>,
}

/// THE ONE user-ask row classifier for a harness transcript:
/// - skips host-written rows (`isMeta`, `isCompactSummary`, `isVisibleInTranscriptOnly`, foreign `origin`)
/// - skips `tool_result` rows (work, not asks)
/// - undoes Claude Code's command wrapper (`<command-name>` + optional `<command-args>`) and
///   leaves host-injected rows (`INJECTED_PREFIXES`) out of the inputs via the import pack's
///   shared function (`pack_source_import::history::claude_code::user_ask_text`)
/// - keeps image-only rows as ask boundaries (`asked: None, image_only: true`).
fn parse_user_ask(entry: &Map<String, Value>) -> Option<ParsedUserAsk> {
    if entry.get("type").and_then(Value::as_str) != Some("user")
        || claude_code::host_wrote_user_map(entry)
    {
        return None;
    }
    let content = &entry.get("message")?["content"];
    if tool_result(content) {
        return None;
    }
    let text = raw_user_text(content).and_then(|s| claude_code::user_ask_text(&s));
    let images = user_images(content);
    let has_image = !images.is_empty() || has_user_image(content);
    (text.is_some() || has_image).then(|| ParsedUserAsk {
        image_only: text.is_none(),
        asked: text,
        images,
    })
}

#[derive(Default)]
pub(super) struct Work {
    images: Vec<String>,
    parts: Vec<Part>,
    calls: BTreeSet<String>,
    restricted_input: bool,
    /// Where the row of its input begins in the transcript; none before the first.
    row: Option<InputRow>,
}

// Scan each original field before JSON quoting or Talk splitting can separate a
// secret from its context. The normal Gate scan still applies to the actual post.
pub(super) fn sensitive(s: &str) -> bool {
    core_secret::scan::first_pattern_in(s.as_bytes(), None).is_some()
}

fn private_input(value: &Value) -> bool {
    match value {
        Value::Array(values) => values.iter().any(private_input),
        Value::Object(fields) => fields.iter().any(|(k, v)| {
            matches!(
                k.to_ascii_lowercase().as_str(),
                "password"
                    | "api_key"
                    | "authorization"
                    | "access_token"
                    | "private_key"
                    | "thinking"
                    | "reasoning"
                    | "transcript"
                    | "transcript_path"
                    | "base64"
            ) || (k == "type" && v == "base64")
                || private_input(v)
        }),
        Value::String(s) => {
            s.trim_start()
                .to_ascii_lowercase()
                .starts_with("data:image/")
                || sensitive(s)
        }
        _ => false,
    }
}

fn nonempty(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.is_empty())
}

fn image(block: &Value) -> Option<&str> {
    let source = &block["source"];
    let reference = nonempty(&block["ref"])
        .or_else(|| nonempty(&source["url"]))
        .or_else(|| nonempty(&source["file_id"]))?;
    (!reference
        .trim_start()
        .to_ascii_lowercase()
        .starts_with("data:"))
    .then_some(reference)
}

fn blocks(content: &Value) -> &[Value] {
    content.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn public_text(block: &Value) -> Option<&str> {
    if block["type"] != "text" {
        return None;
    }
    block["text"].as_str().or_else(|| block["content"].as_str())
}

/// The raw text of what a user's row holds, when it holds any non-whitespace words.
fn raw_user_text(content: &Value) -> Option<String> {
    let texts: Vec<_> = blocks(content).iter().filter_map(public_text).collect();
    let joined = (!texts.is_empty()).then(|| texts.join("\n"));
    content
        .as_str()
        .map(str::to_owned)
        .or(joined)
        .filter(|s| !s.trim().is_empty())
}

fn tool_result(content: &Value) -> bool {
    blocks(content).iter().any(|b| b["type"] == "tool_result")
}

fn is_image_block(block: &Value) -> bool {
    match block["type"].as_str() {
        Some("image" | "image_ref") => {
            let source = &block["source"];
            image(block).is_some()
                || source["type"] == "base64"
                || nonempty(&source["data"]).is_some()
                || nonempty(&source["url"]).is_some()
                || nonempty(&source["file_id"]).is_some()
                || nonempty(&block["ref"]).is_some()
                || nonempty(&block["url"]).is_some()
                || nonempty(&block["data"]).is_some()
                || nonempty(&block["file_id"]).is_some()
                || nonempty(&block["inlineData"]["data"]).is_some()
                || nonempty(&block["inline_data"]["data"]).is_some()
        }
        Some("image_url" | "input_image") => {
            nonempty(&block["image_url"]).is_some()
                || nonempty(&block["image_url"]["url"]).is_some()
                || nonempty(&block["url"]).is_some()
                || nonempty(&block["file_id"]).is_some()
                || nonempty(&block["source"]["url"]).is_some()
                || nonempty(&block["source"]["data"]).is_some()
        }
        _ => false,
    }
}

fn has_user_image(content: &Value) -> bool {
    blocks(content).iter().any(is_image_block)
}

fn user_images(content: &Value) -> Vec<String> {
    blocks(content)
        .iter()
        .filter(|b| matches!(b["type"].as_str(), Some("image" | "image_ref")))
        .filter_map(image)
        .map(str::to_owned)
        .collect()
}

fn parse_ascii_u64(s: &str, range: std::ops::Range<usize>) -> Option<u64> {
    let slice = s.get(range)?;
    slice
        .bytes()
        .all(|c| c.is_ascii_digit())
        .then(|| slice.parse().ok())
        .flatten()
}

/// Days since 1970-01-01 for a valid civil date (H. Hinnant's algorithm).
fn civil_days_since_epoch(year: i64, month: u64, day: u64) -> Option<i64> {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if year < 1970 || day == 0 || day > max_day {
        return None;
    }
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe as i64 - 719_468)
}

/// Parses optional fractional seconds (`.fff...`) into `(milliseconds, remaining_tz_slice)`.
fn parse_frac_ms(rest: &str) -> Option<(u64, &str)> {
    let Some(after_dot) = rest.strip_prefix('.') else {
        return Some((0, rest));
    };
    let len = after_dot.bytes().take_while(u8::is_ascii_digit).count();
    if len == 0 {
        return None;
    }
    let frac = &after_dot.as_bytes()[..len];
    let digit = |i: usize| frac.get(i).map_or(0, |&c| u64::from(c - b'0'));
    Some((digit(0) * 100 + digit(1) * 10 + digit(2), &after_dot[len..]))
}

/// Parses an RFC 3339 timezone suffix (`Z`, `±HH:MM`, or `±HHMM`) into offset seconds.
fn parse_tz_offset_secs(tz: &str) -> Option<i64> {
    match tz.as_bytes() {
        [b'Z' | b'z'] => Some(0),
        [sign @ (b'+' | b'-'), h0, h1, b':', m0, m1] | [sign @ (b'+' | b'-'), h0, h1, m0, m1] => {
            if ![*h0, *h1, *m0, *m1].iter().all(u8::is_ascii_digit) {
                return None;
            }
            let oh = i64::from(h0 - b'0') * 10 + i64::from(h1 - b'0');
            let om = i64::from(m0 - b'0') * 10 + i64::from(m1 - b'0');
            let total = (oh <= 23 && om <= 59).then_some(oh * 3_600 + om * 60)?;
            Some(if *sign == b'-' { -total } else { total })
        }
        _ => None,
    }
}

/// Parses an RFC 3339 timestamp (`YYYY-MM-DDTHH:MM:SS[.frac](Z|±HH:MM)`) into Unix milliseconds.
fn parse_rfc3339_ms(text: &str) -> Option<u64> {
    let s = text.trim();
    let b = s.as_bytes();
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || !matches!(b[10], b'T' | b't' | b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let days = civil_days_since_epoch(
        parse_ascii_u64(s, 0..4)? as i64,
        parse_ascii_u64(s, 5..7)?,
        parse_ascii_u64(s, 8..10)?,
    )?;
    let hour = parse_ascii_u64(s, 11..13)?;
    let minute = parse_ascii_u64(s, 14..16)?;
    let second = parse_ascii_u64(s, 17..19)?;
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let (ms, tz) = parse_frac_ms(s.get(19..)?)?;
    let offset_secs = parse_tz_offset_secs(tz)?;
    let (second, ms) = if second == 60 {
        (59, 999)
    } else {
        (second, ms)
    };
    let tod = (hour * 3_600 + minute * 60 + second) as i64;
    let utc_secs = days
        .checked_mul(86_400)?
        .checked_add(tod)?
        .checked_sub(offset_secs)?;
    let utc_ms = utc_secs.checked_mul(1_000)?.checked_add(ms as i64)?;
    u64::try_from(utc_ms).ok()
}

fn timestamp_ms(value: &Value) -> Option<u64> {
    const LEAST_MS: u64 = 100_000_000_000;
    if let Some(text) = value.as_str() {
        return parse_rfc3339_ms(text);
    }
    if let Some(n) = value.as_u64() {
        return if n >= LEAST_MS {
            Some(n)
        } else {
            n.checked_mul(1_000)
        };
    }
    let f = value.as_f64().filter(|f| f.is_finite() && *f >= 0.0)?;
    let ms = if f >= LEAST_MS as f64 {
        f.floor()
    } else {
        (f * 1_000.0).floor()
    };
    (ms < u64::MAX as f64).then_some(ms as u64)
}

/// The timestamp (epoch milliseconds) of a parsed JSONL transcript row object, when present.
fn row_timestamp_ms_map(entry: &Map<String, Value>) -> Option<u64> {
    entry
        .get("timestamp")
        .or_else(|| entry.get("message").and_then(|m| m.get("timestamp")))
        .and_then(timestamp_ms)
}

/// Whether a parsed JSONL row is work within a turn (assistant output or a tool's result).
fn is_work_entry(entry: &Map<String, Value>) -> bool {
    if entry.get("isMeta") == Some(&Value::Bool(true)) {
        return false;
    }
    match entry.get("type").and_then(Value::as_str) {
        Some("assistant") => true,
        Some("user") => entry
            .get("message")
            .is_some_and(|m| tool_result(&m["content"])),
        _ => false,
    }
}

/// Scans raw JSONL transcript bytes into a [`TranscriptScan`] in one pass using
/// [`parse_user_ask`]. Half-written lines are skipped; returns `None` when the input holds
/// non-whitespace bytes with zero valid JSON object lines.
pub(super) fn scan_transcript_bytes(bytes: &[u8]) -> Option<TranscriptScan> {
    let mut scan = TranscriptScan {
        bytes: bytes.len() as u64,
        ..TranscriptScan::default()
    };
    let mut saw_non_empty = false;
    let mut saw_valid = false;
    let mut pos = 0u64;
    for line in bytes.split_inclusive(|&b| b == b'\n') {
        let row = pos;
        let end = pos + line.len() as u64;
        pos = end;
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        saw_non_empty = true;
        let Ok(Value::Object(entry)) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        saw_valid = true;
        let timestamp_ms = row_timestamp_ms_map(&entry);
        if let Some(parsed) = parse_user_ask(&entry) {
            scan.inputs.push(TranscriptInput {
                row,
                end,
                asked: parsed.asked,
                image_only: parsed.image_only,
                timestamp_ms,
            });
        } else if is_work_entry(&entry) {
            scan.work_rows.push((row, timestamp_ms));
        }
    }
    if saw_non_empty && !saw_valid {
        return None;
    }
    Some(scan)
}

/// Scans a transcript file on disk into a [`TranscriptScan`] without touching `Work` or `unread`.
pub(super) fn scan_transcript_file(path: &str) -> Option<TranscriptScan> {
    let bytes = std::fs::read(path).ok()?;
    scan_transcript_bytes(&bytes)
}

impl Work {
    pub(super) fn text(&mut self, s: &str) {
        self.parts.push(Part::Text(s.to_owned()));
    }

    /// Takes the work of an input that came later in the same turn.
    fn goes_on(&mut self, later: Self) {
        self.parts.extend(later.parts);
        self.restricted_input |= later.restricted_input;
    }

    pub(super) fn spoken(&self) -> String {
        self.parts
            .iter()
            .filter_map(|part| match part {
                Part::Text(s) => Some(s.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn block(&mut self, block: &Value) {
        match block["type"].as_str() {
            Some("text") => {
                if let Some(s) = public_text(block) {
                    self.text(s);
                }
            }
            Some("tool_use" | "tool_call") => self.call(block),
            Some("tool_result") => self.result(block),
            Some("image" | "image_ref") => {
                if let Some(r) = image(block) {
                    self.parts.push(Part::Image(r.to_owned()));
                }
            }
            _ => {}
        }
    }

    fn call(&mut self, block: &Value) {
        let (Some(id), Some(name), Some(input)) = (
            nonempty(&block["id"]),
            nonempty(&block["name"]),
            block.get("input"),
        ) else {
            return;
        };
        self.restricted_input |= private_input(input);
        self.calls.insert(id.to_owned());
        self.parts.push(Part::Call {
            id: id.to_owned(),
            name: name.to_owned(),
            input: input.to_string(),
        });
    }

    /// A result that names no call, or a call that is not among the turn's, is kept all the same: as a result whose
    /// call is not known, paired with no call. Nothing here guesses what it answers.
    fn result(&mut self, block: &Value) {
        let id = nonempty(&block["tool_use_id"]).or_else(|| nonempty(&block["tool_call_id"]));
        let id = id.filter(|id| self.calls.contains(*id));
        let result = |text: &str| Part::Result {
            id: id.map(str::to_owned),
            content: text.to_owned(),
        };
        let content = &block["content"];
        if let Some(s) = content.as_str() {
            self.parts.push(result(s));
        }
        for item in blocks(content) {
            if let Some(s) = public_text(item) {
                self.parts.push(result(s));
            } else if matches!(item["type"].as_str(), Some("image" | "image_ref")) {
                self.block(item);
            }
        }
    }
}

impl Handed {
    /// WHAT WAS SAID IN A TURN THAT WENT ON (row a-session-that-goes-on-in-a-new-process-keeps-its-one-turn) is all that
    /// stands in the transcript since the turn's FIRST ask, not since the last input: the inputs after the first went on
    /// with the turn, and begin no exchange of their own. Asks the one walker (`turn_walk::walk_turn_inputs`).
    pub(super) fn said_since_its_first_ask(&mut self, hook: &Hook, session: Option<&str>) {
        // The part of a turn that was broken off is told by its mark alone.
        if self.broken.is_some() {
            return;
        }
        let open = hook.folder.as_deref().zip(session);
        let open = open
            .and_then(|(folder, session)| OpenMark::read(folder, session))
            .filter(|open| {
                !open.went_on.is_empty()
                    && open.cut.is_none()
                    && open.room == hook.room
                    && open.matches_end(self, hook.room.as_deref())
            });
        let Some(open) = open else { return };
        let Some((first_row, first_image_only)) = self
            .transcript
            .as_ref()
            .zip(self.transcript_scan.as_ref())
            .and_then(|(log, scan)| {
                turn_walk::walk_turn_inputs(&open, log, scan, None, self.asked.as_deref())
                    .first_input_row(scan)
            })
        else {
            return;
        };
        // Map the log's `InputRow` against the exchanges parsed from the transcript (`before` +
        // `work`, each tagged with `Work::row`), never indexing `before` with a `scan.inputs`
        // offset. Failure events scan `transcript_path` without populating `before`/`work`, so
        // their own `asked` and `work` stay untouched.
        let Some(pos) = self
            .before
            .iter()
            .position(|(_, work)| work.row == Some(first_row))
        else {
            return;
        };
        let mut earlier = std::mem::take(&mut self.before);
        let mut turn = earlier.drain(pos..);
        if let Some((asked, work)) = turn.next() {
            let last_work = std::mem::replace(&mut self.work, work);
            self.asked = asked;
            self.asked_image = first_image_only;
            for (_, later) in turn {
                self.work.goes_on(later);
            }
            self.work.goes_on(last_work);
        }
    }

    pub(super) fn event(o: Map<String, Value>) -> Self {
        use base64::Engine;
        let log = SessionLog::of(&o);
        if log.invalid() {
            return Self::rejected("the carried session log is incomplete or malformed");
        }
        let session_exchange = match o.get("session_exchange") {
            None | Some(Value::Null) => None,
            Some(Value::String(encoded)) => {
                let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(encoded) else {
                    return Self::rejected(
                        "the carried session exchange is incomplete or malformed",
                    );
                };
                Some(bytes)
            }
            Some(_) => {
                return Self::rejected("the carried session exchange is incomplete or malformed");
            }
        };
        let field = |key: &str| o.get(key).and_then(Value::as_str);
        let mut end = Self {
            session: session_of(&o),
            asked: field("asked")
                .or_else(|| field("prompt"))
                .map(str::to_owned),
            unread: field("unread")
                .map(|why| one_line(why, 600))
                .filter(|why| !why.is_empty()),
            broken: Broken::told(&o),
            log,
            ..Self::default()
        };
        let said = field("said")
            .or_else(|| field("response"))
            .or_else(|| field("last_assistant_message"));
        // The adapter's word that the turn ended and said nothing: no answer is missing then.
        let silent = o.get("no_words") == Some(&Value::Bool(true));
        let died = end.broken.is_some();
        let far_own = field("transcript_path")
            .is_none()
            .then(|| {
                (!end.log.alone()
                    && !end.log.is_other_harness()
                    && o.get("exchange_parts").is_none()
                    && session_exchange.is_none())
                .then(|| end.log.carried_own())
                .flatten()
                .map(|(name, bytes)| (name.to_owned(), bytes.to_vec()))
            })
            .flatten();
        let far_stretch = field("transcript_path")
            .is_none()
            .then(|| {
                (!end.log.alone()
                    && !end.log.is_other_harness()
                    && o.get("exchange_parts").is_none())
                .then(|| {
                    session_exchange
                        .as_ref()
                        .and_then(|bytes| CarriedStretch::from_event(&o, bytes.clone()))
                })
                .flatten()
            })
            .flatten();
        // What its log holds last may be an earlier turn's, or the end of a longer one: the open turn's mark tells which
        // part is its own, and a differing end uses it to record the cut.
        end.transcript = field("transcript_path").and_then(Transcript::now);
        let far_scan_only = died || end.unread.is_some();
        if died && let Some(path) = field("transcript_path") {
            end.transcript_scan = scan_transcript_file(path);
            if let (Some(t), Some(scan)) = (end.transcript.as_mut(), end.transcript_scan.as_ref()) {
                t.set_bytes(scan.bytes);
            }
        } else if far_scan_only && let Some((name, bytes)) = &far_own {
            end.transcript = Transcript::far(name, bytes.len() as u64);
            end.transcript_scan = scan_transcript_bytes(bytes);
        } else if far_scan_only && let Some(stretch) = &far_stretch {
            end.transcript = stretch.transcript_with_bytes();
            end.transcript_scan =
                scan_transcript_bytes(&stretch.bytes).map(|scan| scan.from_offset(stretch.offset));
        }
        if let Some(path) = field("transcript_path").filter(|_| !died) {
            end.transcript(path, said.is_some() || silent);
        } else if let Some(parts) = o.get("exchange_parts") {
            let Some(parts) = parts.as_array() else {
                end.unread = Some("exchange_parts is not an array".into());
                return end;
            };
            for part in parts {
                end.work.block(part);
            }
        } else if !far_scan_only && !end.log.alone() {
            if let Some((name, bytes)) = far_own {
                end.carried_whole(&name, &bytes, said.is_some());
            } else if let Some(stretch) = far_stretch {
                end.carried_stretch(&stretch, said.is_some());
            } else if said.is_none() {
                end.carried_exchange(session_exchange);
            }
        }
        // The adapter also supplies a joined summary, empty for tool-only work.
        if let Some(s) = said
            && (!s.is_empty() || end.work.parts.is_empty())
            && !end.work.parts.iter().any(|p| matches!(p, Part::Text(_)))
        {
            end.work.text(s);
        }
        // Words that are given all the same are the turn's answer.
        let answered = said.is_some_and(|said| !said.trim().is_empty());
        end.no_words = silent && !answered && end.unread.is_none();
        end
    }

    fn carried_whole(&mut self, name: &str, bytes: &[u8], fallback: bool) {
        match std::str::from_utf8(bytes) {
            Ok(log) => {
                self.transcript = Transcript::far(name, bytes.len() as u64);
                self.lines(log);
            }
            Err(_) if !fallback => self.lines(&String::from_utf8_lossy(bytes)),
            Err(_) => {}
        }
    }

    fn carried_stretch(&mut self, stretch: &CarriedStretch, fallback: bool) {
        match std::str::from_utf8(&stretch.bytes) {
            Ok(exchange) => {
                self.transcript = stretch.transcript();
                self.read_lines(exchange, false, stretch.offset);
            }
            Err(_) if !fallback => {
                self.unread = Some("the transcript could not be read: it is not UTF-8".into());
            }
            Err(_) => {}
        }
    }

    fn carried_exchange(&mut self, session_exchange: Option<Vec<u8>>) {
        match session_exchange.map(String::from_utf8) {
            Some(Ok(exchange)) => self.lines(&exchange),
            // It came whole: the log itself is no text there, as `transcript` says of one that lies here.
            Some(Err(_)) => {
                self.unread = Some("the transcript could not be read: it is not UTF-8".into());
            }
            None => {
                if let Some(log) = self.log.carried() {
                    self.lines(&log);
                }
            }
        }
    }

    fn transcript(&mut self, path: &str, fallback: bool) {
        let log = match std::fs::read_to_string(path) {
            Ok(log) => log,
            Err(_) if fallback => return,
            Err(e) => {
                self.unread = Some(format!("the transcript {path} could not be read: {e}"));
                return;
            }
        };
        self.lines(&log);
        if let (Some(t), Some(scan)) = (self.transcript.as_mut(), self.transcript_scan.as_ref()) {
            t.set_bytes(scan.bytes);
        }
    }

    pub(super) fn lines(&mut self, log: &str) {
        self.read_lines(log, false, 0);
    }

    /// Reads assistant work and tool results from a transcript stretch already bounded by the one
    /// walker (`turn_walk::walk_turn_inputs`): any user ask rows inside are this turn's own
    /// continuations, so no ask-ownership decision happens here.
    pub(super) fn lines_of_stretch(&mut self, log: &str) {
        self.read_lines(log, true, 0);
    }

    fn read_lines(&mut self, log: &str, bounded_stretch: bool, offset: u64) {
        let mut scan = TranscriptScan {
            from: offset,
            bytes: offset.saturating_add(log.len() as u64),
            ..TranscriptScan::default()
        };
        let mut next = offset;
        for line in log.split_inclusive('\n') {
            let row = next;
            let end = next + line.len() as u64;
            next = end;
            if line.trim().is_empty() {
                continue;
            }
            let Ok(Value::Object(entry)) = serde_json::from_str(line) else {
                // A turn that was broken off may leave a line half written: the others stand.
                if self.broken.is_some() {
                    continue;
                }
                self.unread = Some("the transcript could not be read as JSON lines".into());
                return;
            };
            if entry.get("isMeta") == Some(&Value::Bool(true)) {
                continue;
            }
            let Some(message) = entry.get("message") else {
                continue;
            };
            let content = &message["content"];
            let timestamp_ms = row_timestamp_ms_map(&entry);
            match entry.get("type").and_then(Value::as_str) {
                Some("user") => {
                    if tool_result(content) {
                        scan.work_rows.push((row, timestamp_ms));
                        for block in blocks(content) {
                            self.work.block(block);
                        }
                        continue;
                    }
                    let Some(parsed) = parse_user_ask(&entry) else {
                        continue;
                    };
                    if bounded_stretch {
                        continue;
                    }
                    if self.broken.is_some() {
                        break;
                    }
                    self.record_user_ask(parsed, row, end, timestamp_ms, &mut scan);
                }
                Some("assistant") => {
                    scan.work_rows.push((row, timestamp_ms));
                    if let Some(s) = content.as_str() {
                        self.work.text(s);
                    }
                    for block in blocks(content) {
                        self.work.block(block);
                    }
                }
                _ => {}
            }
        }
        if !bounded_stretch && self.transcript.is_some() {
            self.transcript_scan = Some(scan);
        }
    }

    fn record_user_ask(
        &mut self,
        parsed: ParsedUserAsk,
        row: u64,
        end: u64,
        timestamp_ms: Option<u64>,
        scan: &mut TranscriptScan,
    ) {
        scan.inputs.push(TranscriptInput {
            row,
            end,
            asked: parsed.asked.clone(),
            image_only: parsed.image_only,
            timestamp_ms,
        });
        let work = Work {
            images: parsed.images,
            row: Some(InputRow(row)),
            ..Work::default()
        };
        let work = std::mem::replace(&mut self.work, work);
        let asked = std::mem::replace(&mut self.asked, parsed.asked);
        self.asked_image = parsed.image_only;
        if work.row.is_some() {
            self.before.push((asked, work));
        }
    }
}

// Counts are of bytes, before Talk splits each PartArgs on character boundaries.
// Only these counts delimit fields: even a literal complete frame is just payload.
fn field(value: &str) -> String {
    format!("{}:{value}", value.len())
}

impl Part {
    fn restricted(&self) -> bool {
        match self {
            Part::Text(s) | Part::Image(s) => sensitive(s),
            Part::Call { id, name, input } => sensitive(id) || sensitive(name) || sensitive(input),
            Part::Result { id, content } => {
                id.as_deref().is_some_and(sensitive) || sensitive(content)
            }
        }
    }

    fn record(&self) -> String {
        match self {
            Part::Text(s) => format!("\nlead text {}", field(s)),
            Part::Image(r) => format!("\nlead image_ref {}", field(r)),
            Part::Call { id, name, input } => format!(
                "\nlead tool_call {}{}{}",
                field(id),
                field(name),
                field(input)
            ),
            // A result whose call is not known has an empty call id: no call has one (`Work::call`).
            Part::Result { id, content } => {
                let id = id.as_deref().unwrap_or_default();
                format!("\nlead tool_result {}{}", field(id), field(content))
            }
        }
    }
}

impl Handed {
    pub(super) fn restricted(&self) -> bool {
        self.work.restricted_input
            || self.asked.as_deref().is_some_and(sensitive)
            || self.unread.as_deref().is_some_and(sensitive)
            || matches!(&self.broken, Some(Broken::Died(why)) if sensitive(why))
            || sensitive(&self.plain)
            || self.work.images.iter().any(|image| sensitive(image))
            || self.work.parts.iter().any(Part::restricted)
    }

    pub(super) fn empty(&self) -> bool {
        self.asked.is_none()
            && !self.asked_image
            && self.work.parts.is_empty()
            && self.plain.is_empty()
            && self.unread.is_none()
            && self.broken.is_none()
            && !self.no_words
    }

    pub(super) fn recording(&self, opened: Option<&str>, wrote: &str, seat: &str) -> Vec<String> {
        let wrote = &self.log.named(wrote);
        if self.unread.is_some()
            || self.broken.is_some()
            || (opened.is_none() && !self.plain.is_empty())
        {
            let text = opened.map_or_else(|| self.whole(), |o| self.going_on(o));
            return vec![completion_text(text, wrote, seat)];
        }
        let mut parts = vec![self.source(opened)];
        parts.extend(self.work.parts.iter().map(Part::record));
        if self.work.parts.is_empty() {
            parts.push(format!("\nlead text {}", field(&self.plain)));
        }
        let silent = self.no_words.then(|| format!("\n{NO_WORDS}"));
        let trailer = completion_text(silent.unwrap_or_default(), wrote, seat);
        parts
            .last_mut()
            .unwrap()
            .push_str(&format!("\nend {}", field(&trailer)));
        parts
    }

    fn source(&self, opened: Option<&str>) -> String {
        let previous = opened
            .and_then(|o| o.split_once(&format!("\n{ASKED}")))
            .map(|(_, s)| s);
        let mut source = match previous {
            Some(s)
                if !self.asked_image
                    && self
                        .asked
                        .as_ref()
                        .is_none_or(|asked| flat(asked) == flat(s)) =>
            {
                format!("{HEADER}\nexternal opened {}:", s.len())
            }
            _ => format!(
                "{HEADER}\nexternal text {}",
                field(self.asked.as_deref().unwrap_or_default())
            ),
        };
        for image in &self.work.images {
            source.push_str(&format!("\nexternal image_ref {}", field(image)));
        }
        source
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tool_only_stop_neither_invents_a_result_nor_speaks_the_summary() {
        let event = json!({"asked": "read", "said": "", "exchange_parts": [
            {"type":"tool_call", "id":"one", "name":"read", "input":{}},
            {"type":"tool_result", "tool_call_id":"two", "content":"unrelated"},
            {"type":"tool_result", "tool_call_id":"one"}
        ]});
        let end = Handed::of(&event.to_string());
        // The result that names a call not among the turn's is kept, as one whose call is not known.
        let [Part::Call { id, .. }, Part::Result { id: None, content }] = &end.work.parts[..]
        else {
            panic!("the call, then the result whose call is not known");
        };
        assert_eq!((id.as_str(), content.as_str()), ("one", "unrelated"));
        assert!(!end.restricted());
    }

    #[test]
    fn private_input_refuses_the_whole_recording() {
        let event = json!({"asked":"read", "said":"done", "exchange_parts":[
            {"type":"tool_call", "id":"one", "name":"read", "input":{"nested":[{"password":"private"}]}}
        ]});
        assert!(Handed::of(&event.to_string()).restricted());
    }

    #[test]
    fn a_broken_turn_stops_reading_at_a_user_ask_row() {
        let mut cut = Handed::cut(None, None);
        let log = [
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "first turn words"}]}}),
            json!({"type": "user", "message": {"content": "later ask"}}),
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "later answer"}]}}),
        ]
        .map(|row| row.to_string())
        .join("\n");
        cut.lines(&log);
        assert_eq!(cut.work.spoken(), "first turn words");
    }

    proptest::proptest! {
        #[test]
        fn rfc3339_timestamp_round_trips_utc_seconds_and_millis(
            secs in 0u64..4_102_444_800u64,
            ms in 0u64..1_000u64,
        ) {
            let base = crate::hook::utc_text(secs);
            let with_ms = format!("{}.{ms:03}Z", base.trim_end_matches('Z'));
            proptest::prop_assert_eq!(parse_rfc3339_ms(&base), Some(secs * 1_000));
            proptest::prop_assert_eq!(parse_rfc3339_ms(&with_ms), Some(secs * 1_000 + ms));
        }
    }
}
