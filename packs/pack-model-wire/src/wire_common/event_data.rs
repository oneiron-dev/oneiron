use super::fail;
use crate::forms::{FailureClass, WireResult};

/// One SSE record. The wire reader, not the framer, interprets its data.
#[derive(Debug, PartialEq, Eq)]
pub struct EventRecord {
    pub event: Option<String>,
    pub data: String,
}

/// Incremental SSE framing for one byte stream.
#[derive(Debug, Default)]
pub struct EventData {
    line: Vec<u8>,
    past_first_line: bool,
    after_cr: bool,
    failed: bool,
    fields: Fields,
}

impl EventData {
    pub fn new() -> Self {
        Self::default()
    }

    /// Return records as soon as their blank line arrives. An invalid UTF-8 line ends
    /// the stream with an error, after any records already completed in this push.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<WireResult<EventRecord>> {
        let mut records = Vec::new();
        if self.failed {
            return records;
        }
        for &byte in bytes {
            if !self.line_ended(byte) {
                continue;
            }
            match line_text(&self.line, self.past_first_line) {
                Ok(line) => {
                    records.extend(self.fields.read(line).map(Ok));
                    self.line.clear();
                    self.past_first_line = true;
                }
                Err(error) => {
                    self.failed = true;
                    records.push(Err(error));
                    break;
                }
            }
        }
        records
    }

    // CR is a complete terminator on its own. Swallow just the LF immediately after it.
    fn line_ended(&mut self, byte: u8) -> bool {
        let after_cr = self.after_cr;
        self.after_cr = byte == b'\r';
        match byte {
            b'\r' => true,
            b'\n' => !after_cr,
            _ => {
                self.line.push(byte);
                false
            }
        }
    }

    /// EOF checks the unfinished line and record; it is never a dispatch boundary.
    pub fn finish(self) -> WireResult<()> {
        let tail = line_text(&self.line, self.past_first_line)?;
        if !tail.is_empty() || self.fields.event.is_some() || self.fields.data.is_some() {
            return Err(fail(FailureClass::CutAfterSend, "truncated SSE record"));
        }
        Ok(())
    }
}

// Neither CR nor LF can occur inside a UTF-8 code point, so decode each line only once.
fn line_text(bytes: &[u8], past_first_line: bool) -> WireResult<&str> {
    let line = std::str::from_utf8(bytes)
        .map_err(|_| fail(FailureClass::InvalidRequest, "invalid SSE UTF-8"))?;
    if past_first_line {
        return Ok(line);
    }
    Ok(line.strip_prefix('\u{feff}').unwrap_or(line))
}

#[derive(Debug, Default)]
struct Fields {
    event: Option<String>,
    data: Option<String>,
}

impl Fields {
    fn read(&mut self, line: &str) -> Option<EventRecord> {
        if line.is_empty() {
            let Self { event, data } = std::mem::take(self);
            return data.map(|data| EventRecord { event, data });
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => self.event = Some(value.to_owned()),
            "data" => match &mut self.data {
                None => self.data = Some(value.to_owned()),
                Some(data) => {
                    data.push('\n');
                    data.push_str(value);
                }
            },
            _ => {}
        }
        None
    }
}
