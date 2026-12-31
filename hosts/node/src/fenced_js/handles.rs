//! Local result frames and cards. The Store owns this table, including the
//! unfinished frame stream. A chunk is a range, never another allocation.

use base64::{Engine, engine::general_purpose::STANDARD};
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const BUDGET: usize = 32 << 20;
const FULL: &str = "byte handles exceed the 32 MiB limit; split the data across runs";
pub(super) const INLINE: usize = 256 << 10;
// Even a page of control characters, both escaped text and byte values,
// fits the component's one-message bridge.
const PAGE: usize = 64 << 10;
const PAGE_ITEMS: usize = 64;

#[derive(Default)]
pub(super) struct Handles {
    values: BTreeMap<String, Box<[u8]>>,
    names: BTreeMap<String, String>,
    used: usize,
    staging: Vec<u8>,
}

struct Span<'a> {
    key: &'a str,
    offset: usize,
    data: &'a [u8],
}

fn checksum(bytes: &[u8]) -> String {
    core_base::hex::encode(digest(&SHA256, bytes).as_ref())
}

impl Handles {
    fn room(&self, size: usize) -> Result<(), String> {
        if size > BUDGET - self.used - self.staging.len() {
            return Err(FULL.into());
        }
        // Bound metadata too, including stores of empty strings.
        if self.values.len() >= 4096 {
            return Err("too many byte handles in this run".into());
        }
        Ok(())
    }

    pub(super) fn frame(&mut self, start: bool, bytes: &[u8]) -> Result<u64, String> {
        if start {
            self.staging.clear();
        }
        if let Err(why) = self.room(bytes.len()) {
            self.staging = Vec::new();
            return Err(why);
        }
        self.staging.reserve_exact(bytes.len());
        self.staging.extend_from_slice(bytes);
        Ok(bytes.len() as u64)
    }

    pub(super) fn save(&mut self, bytes: Vec<u8>) -> Result<Value, String> {
        let len = bytes.len();
        self.room(len)?;
        // Keep references deterministic on replay, without letting an old
        // slot number alone select a different payload in a fresh run.
        let key = format!("bytes:{}:{}", self.values.len(), checksum(&bytes));
        self.values.insert(key.clone(), bytes.into_boxed_slice());
        self.used += len;
        Ok(json!({"handle": key, "bytes": len, "length": len}))
    }

    fn bind(&mut self, name: Option<&str>) -> Result<Value, String> {
        let data = std::mem::take(&mut self.staging);
        if let Some(name) = name
            && (name.is_empty()
                || name.len() > 256
                || name.contains('#')
                || name.starts_with("bytes:"))
        {
            return Err("invalid byte handle name".into());
        }
        let mut card = self.save(data)?;
        if let Some(name) = name {
            self.names
                .insert(name.into(), card["handle"].as_str().unwrap().into());
            card["name"] = Value::from(name);
        }
        Ok(card)
    }

    fn span(&self, reference: &str) -> Result<Span<'_>, String> {
        let (key, range) = reference
            .split_once('#')
            .map_or((reference, None), |(k, r)| (k, Some(r)));
        let key = self.names.get(key).map_or(key, String::as_str);
        let (key, bytes) = self
            .values
            .get_key_value(key)
            .ok_or("unknown byte handle")?;
        let mut span = Span {
            key,
            offset: 0,
            data: bytes,
        };
        if let Some(range) = range {
            let bad = "invalid byte handle range";
            let (start, end) = range.split_once('-').ok_or(bad)?;
            span.offset = start.parse().map_err(|_| bad)?;
            span.data = bytes
                .get(span.offset..end.parse().map_err(|_| bad)?)
                .ok_or(bad)?;
        }
        Ok(span)
    }

    pub(super) fn call(&mut self, name: &str, input: &str) -> Result<String, String> {
        let ask: Value = serde_json::from_str(input).map_err(|_| "invalid byte request")?;
        let reference = || ask["ref"].as_str().ok_or("missing byte handle");
        let result = match name {
            "store" => self.bind(ask["name"].as_str())?,
            "slice" => self.span(reference()?)?.slice(&ask)?,
            "chunks" => self.span(reference()?)?.chunks(&ask)?,
            "search" => self.span(reference()?)?.search(&ask)?,
            "runnerCall" => {
                self.codec(reference()?, ask["codec"].as_str().ok_or("missing codec")?)?
            }
            _ => return super::denied(),
        };
        Ok(result.to_string())
    }

    // The WIT text frames already carry UTF-8. Reuse their backing handle
    // for a large encoding or a valid decode, rather than charging it twice.
    fn codec(&mut self, reference: &str, op: &str) -> Result<Value, String> {
        let bytes = self.span(reference)?.data;
        let data = match op {
            "toBase64" => STANDARD.encode(bytes).into_bytes(),
            "fromBase64" => STANDARD
                .decode(bytes)
                .map_err(|e| format!("invalid base64: {e}"))?,
            "decode" | "encode" => {
                let text = String::from_utf8_lossy(bytes);
                if bytes.len() > PAGE && matches!(text, std::borrow::Cow::Borrowed(_)) {
                    let length = if op == "decode" {
                        text.encode_utf16().count()
                    } else {
                        bytes.len()
                    };
                    return Ok(json!({"handle":reference,"bytes":bytes.len(),"length":length}));
                }
                text.into_owned().into_bytes()
            }
            _ => return Err("unknown byte codec".into()),
        };
        if data.len() > PAGE {
            return self.save(data);
        }
        if matches!(op, "toBase64" | "decode") {
            Ok(Value::String(
                String::from_utf8(data).map_err(|e| e.to_string())?,
            ))
        } else {
            Ok(json!(data))
        }
    }

    /// Only card references in our namespace denote bytes. Ordinary fields
    /// called `handle` or `ref` in a verb's form keep their original meaning.
    pub(super) fn argument(&self, text: &str) -> Result<Option<Value>, String> {
        if !text.contains("bytes:") && !text.contains(r#""0":"#) {
            return Ok(None);
        }
        let mut value = serde_json::from_str(text).map_err(|_| super::DOOR_FRAME)?;
        let mut remaining = BUDGET;
        if self.expand(&mut value, &mut remaining)? {
            Ok(Some(value))
        } else {
            Ok(None)
        }
    }

    fn expand(&self, value: &mut Value, remaining: &mut usize) -> Result<bool, String> {
        if let Some(fields) = value.as_object() {
            let key = fields
                .get("handle")
                .or_else(|| fields.get("ref"))
                .and_then(Value::as_str);
            if let Some(key) = key.filter(|key| key.starts_with("bytes:")) {
                let data = self.span(key)?.data;
                // Multiple references to one handle must not amplify a small
                // request into an unbounded host-side form.
                *remaining = remaining.checked_sub(data.len()).ok_or(FULL)?;
                *value = if fields.get("utf8") == Some(&Value::Bool(true)) {
                    Value::String(std::str::from_utf8(data).map_err(|e| e.to_string())?.into())
                } else {
                    Value::Array(data.iter().copied().map(Value::from).collect())
                };
                return Ok(true);
            }
            // JSON.stringify(Uint8Array) writes an object with numeric keys.
            if fields.contains_key("0")
                && (0..fields.len()).all(|i| {
                    fields
                        .get(&i.to_string())
                        .and_then(Value::as_u64)
                        .is_some_and(|n| n <= 255)
                })
            {
                *value = Value::Array(
                    (0..fields.len())
                        .map(|i| fields[&i.to_string()].clone())
                        .collect(),
                );
                return Ok(true);
            }
        }
        let mut changed = false;
        match value {
            Value::Object(fields) => {
                for v in fields.values_mut() {
                    changed |= self.expand(v, remaining)?;
                }
            }
            Value::Array(items) => {
                for v in items {
                    changed |= self.expand(v, remaining)?;
                }
            }
            _ => (),
        }
        Ok(changed)
    }

    pub(super) fn shorten(&mut self, value: &mut Value) -> Result<(), String> {
        match value {
            Value::Array(items) => {
                if items.len() > INLINE
                    && items.iter().all(|n| n.as_u64().is_some_and(|n| n <= 255))
                {
                    self.room(items.len())?;
                    let bytes = items.iter().map(|n| n.as_u64().unwrap() as u8).collect();
                    *value = self.save(bytes)?;
                } else {
                    for v in items {
                        self.shorten(v)?;
                    }
                }
            }
            Value::Object(fields) => {
                for v in fields.values_mut() {
                    self.shorten(v)?;
                }
            }
            _ => (),
        }
        Ok(())
    }
}

fn number(value: &Value, default: usize) -> Result<usize, String> {
    if value.is_null() {
        return Ok(default);
    }
    value
        .as_u64()
        .and_then(|n| n.try_into().ok())
        .ok_or_else(|| "expected a non-negative byte index".into())
}

impl Span<'_> {
    fn slice(&self, ask: &Value) -> Result<Value, String> {
        let data = self.data;
        let (start, end) = if let Some(lines) = ask["lines"].as_array() {
            let line = |n| {
                data.split_inclusive(|&b| b == b'\n')
                    .take(n)
                    .map(<[u8]>::len)
                    .sum()
            };
            let first = number(lines.first().unwrap_or(&Value::Null), 0)?;
            let last = number(lines.get(1).unwrap_or(&Value::Null), data.len())?;
            (line(first), line(last))
        } else if let Some(bytes) = ask["bytes"].as_array() {
            (
                number(bytes.first().unwrap_or(&Value::Null), 0)?,
                number(bytes.get(1).unwrap_or(&Value::Null), data.len())?,
            )
        } else {
            let start = number(&ask["start"], number(&ask["offset"], 0)?)?;
            let len = number(&ask["length"], data.len())?;
            (start, number(&ask["end"], start.saturating_add(len))?)
        };
        let end = end.min(data.len());
        let range = data.get(start..end).ok_or("invalid slice range")?;
        let mut size = PAGE.min(range.len());
        // Do not break a UTF-8 character at an automatic page boundary.
        if size < range.len()
            && let Err(e) = std::str::from_utf8(&range[..size])
            && e.error_len().is_none()
        {
            size = e.valid_up_to();
        }
        let piece = &range[..size];
        let at = start + size;
        let next = (at < end).then(|| json!({"bytes":[at,end]}));
        Ok(
            json!({"text":String::from_utf8_lossy(piece), "bytes":piece, "start":start, "end":at,
            "next":next, "done":at == end}),
        )
    }

    fn chunks(&self, ask: &Value) -> Result<Value, String> {
        let size = number(&ask["bytes"], number(&ask["max_bytes"], PAGE)?)?;
        let mut at = number(&ask["cursor"], 0)?;
        if size == 0 || at > self.data.len() {
            return Err("invalid chunk size or cursor".into());
        }
        let limit = number(&ask["limit"], PAGE_ITEMS)?.clamp(1, PAGE_ITEMS);
        let mut chunks = Vec::new();
        while at < self.data.len() && chunks.len() < limit {
            let end = at.saturating_add(size).min(self.data.len());
            let key = format!("{}#{}-{}", self.key, self.offset + at, self.offset + end);
            chunks.push(json!({"ref":key, "start":at, "end":end, "bytes":end-at,
                "sha256":checksum(&self.data[at..end])}));
            at = end;
        }
        let done = at == self.data.len();
        Ok(json!({"chunks":chunks, "next":(!done).then_some(at), "done":done}))
    }

    fn search(&self, ask: &Value) -> Result<Value, String> {
        let pattern = ask["pattern"].as_str().ok_or("expected a search string")?;
        let mut base = number(&ask["cursor"], 0)?;
        if pattern.is_empty() || base > self.data.len() {
            return Err("invalid search pattern or cursor".into());
        }
        let limit = number(&ask["limit"], PAGE_ITEMS)?.clamp(1, PAGE_ITEMS);
        let mut matches = Vec::new();
        let mut next = None;
        // A UTF-8 needle cannot cross an invalid sequence. Search the valid
        // runs without copying or changing the original byte offsets.
        'search: for part in self.data[base..].utf8_chunks() {
            for (i, _) in part.valid().match_indices(pattern) {
                let at = base + i;
                if matches.len() == limit {
                    next = Some(at);
                    break 'search;
                }
                matches.push(json!({"start":at,"end":at + pattern.len()}));
            }
            base += part.valid().len() + part.invalid().len();
        }
        Ok(json!({"matches":matches,"next":next,"done":next.is_none()}))
    }
}
