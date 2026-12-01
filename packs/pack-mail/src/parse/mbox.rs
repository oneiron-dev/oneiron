// PORTED FROM crates/oneiron/src/mail_pack/mbox.rs @ fc850abbb26
//! An mbox stream's messages, one at a time, over a reader handed in. A message starts at a separator line shaped
//! `From <who> <weekday> <month> <day> <time> [<zone>] <year>`, the first line or one after a blank line. A body line
//! escaped as `>From ` (any number of `>`) loses one `>` (mboxrd); length-delimited mbox variants are not read. The
//! reader keeps its byte offset, so a read goes on from where the last one stopped, and holds at most one bounded line
//! at a time. The zipped archive an export comes in is not read here.

use std::io::{self, BufRead};

/// How much of an mbox stream is held at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MboxBounds {
    /// The largest message read; a larger one is passed over whole (its `raw` is empty).
    pub message: usize,
    /// The longest line held; a longer one makes its message too large.
    pub line: usize,
}

impl MboxBounds {
    pub const DEFAULT: MboxBounds = MboxBounds { message: 64 * 1024 * 1024, line: 1024 * 1024 };
}

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// One message of an mbox stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MboxMessage {
    /// Its separator line, without its line break.
    pub separator: String,
    /// The message, separator excluded, `>From ` lines unescaped.
    pub raw: Vec<u8>,
    /// Whether it was larger than the bound; `raw` is then empty.
    pub oversized: bool,
}

/// Reads an mbox stream message by message.
pub struct MboxReader<R: BufRead> {
    reader: R,
    bounds: MboxBounds,
    /// The stream offset of the next byte read.
    offset: u64,
    /// The next message's separator and its offset, read already.
    pending: Option<(String, u64)>,
    /// Where the separator of the message last given starts.
    given_at: u64,
}

fn is_blank(line: &[u8]) -> bool {
    line == b"\n" || line == b"\r\n"
}

fn separator_text(line: &[u8]) -> String {
    String::from_utf8_lossy(line).trim_end_matches(['\r', '\n']).to_owned()
}

/// Whether a line is an mbox separator: `From `, a sender word, a weekday, a month, a day, a clock time and, last, a
/// four-digit year.
fn is_separator(line: &[u8]) -> bool {
    if !line.starts_with(b"From ") {
        return false;
    }
    let text = String::from_utf8_lossy(line);
    let words: Vec<&str> = text.split_whitespace().skip(1).collect();
    let [sender, weekday, month, day, time, ..] = words.as_slice() else { return false };
    let digits = |word: &str| !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit());
    !sender.is_empty()
        && WEEKDAYS.contains(weekday)
        && MONTHS.contains(month)
        && day.len() <= 2
        && digits(day)
        && time.split(':').count() >= 2
        && time.split(':').all(digits)
        && words.last().is_some_and(|year| year.len() == 4 && digits(year))
}

/// A body line escaped as `>From ` (any number of `>`) loses one `>`.
fn unescape(line: &[u8]) -> &[u8] {
    let quoted = line.iter().take_while(|&&b| b == b'>').count();
    if quoted > 0 && line[quoted..].starts_with(b"From ") { &line[1..] } else { line }
}

impl<R: BufRead> MboxReader<R> {
    /// A reader over `reader`, whose first byte is at stream offset `offset`.
    pub const fn new(reader: R, offset: u64, bounds: MboxBounds) -> Self {
        Self { reader, bounds, offset, pending: None, given_at: offset }
    }

    /// The stream offset of the next message: where a later read goes on from.
    pub fn resume_offset(&self) -> u64 {
        self.pending.as_ref().map_or(self.offset, |(_, offset)| *offset)
    }

    /// The stream offset of the separator of the message [`Self::next_message`] gave last.
    pub fn message_offset(&self) -> u64 {
        self.given_at
    }

    /// Reads one line into `line`, at most the line bound of it (the rest is passed over). Answers whether a line was
    /// read, and whether it was cut.
    fn read_line(&mut self, line: &mut Vec<u8>) -> io::Result<(bool, bool)> {
        line.clear();
        let (mut cut, mut read_any) = (false, false);
        loop {
            let available = self.reader.fill_buf()?;
            if available.is_empty() {
                return Ok((read_any, cut));
            }
            read_any = true;
            let (taken, ended) = available.iter().position(|&b| b == b'\n').map_or((available.len(), false), |n| (n + 1, true));
            let room = self.bounds.line.saturating_sub(line.len());
            cut |= taken > room;
            line.extend_from_slice(&available[..taken.min(room)]);
            self.reader.consume(taken);
            self.offset = self.offset.checked_add(taken as u64).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "the mbox offset passes its scale"))?;
            if ended {
                return Ok((true, cut));
            }
        }
    }

    /// The next message, or `None` at the end of the stream.
    pub fn next_message(&mut self) -> io::Result<Option<MboxMessage>> {
        let mut line = Vec::new();
        let separator = match self.pending.take() {
            Some((separator, at)) => {
                self.given_at = at;
                separator
            }
            None => loop {
                let start = self.offset;
                let (read, cut) = self.read_line(&mut line)?;
                if !read {
                    return Ok(None);
                }
                // A line cut at the line bound is never a separator, whatever its kept start looks like.
                if !cut && is_separator(&line) {
                    self.given_at = start;
                    break separator_text(&line);
                }
            },
        };
        let (mut raw, mut oversized, mut previous_blank) = (Vec::new(), false, true);
        loop {
            let start = self.offset;
            let (read, cut) = self.read_line(&mut line)?;
            if !read {
                break;
            }
            if previous_blank && !cut && is_separator(&line) {
                self.pending = Some((separator_text(&line), start));
                break;
            }
            previous_blank = is_blank(&line);
            let text = unescape(&line);
            oversized |= cut || raw.len() + text.len() > self.bounds.message;
            if oversized {
                raw = Vec::new();
            } else {
                raw.extend_from_slice(text);
            }
        }
        // The blank line before the next separator belongs to the separator (an empty message's only line too).
        if is_blank(&raw) {
            raw.clear();
        } else if raw.ends_with(b"\r\n\r\n") {
            raw.truncate(raw.len() - 2);
        } else if raw.ends_with(b"\n\n") {
            raw.truncate(raw.len() - 1);
        }
        Ok(Some(MboxMessage { separator, raw, oversized }))
    }
}

/// The messages of one stretch of an mbox stream held in memory: for each, the offset in the stretch where its
/// separator line starts, and the message with its `>From ` lines restored. A message over the default bounds
/// carries its mark ([`MboxMessage::oversized`]) and no bytes: the caller tells it from an empty message.
pub fn mbox_messages(stretch: &[u8]) -> Vec<(u64, MboxMessage)> {
    let mut reader = MboxReader::new(stretch, 0, MboxBounds::DEFAULT);
    let mut out = Vec::new();
    // A read from memory has no error to give.
    while let Ok(Some(message)) = reader.next_message() {
        out.push((reader.message_offset(), message));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const SEPARATOR: &str = "From sender@example.org Mon Jan  5 10:00:00 2026";

    /// An mboxrd stream of `bodies`, each line ending `\n`, every `>*From ` line given one more `>`.
    fn write_mboxrd(bodies: &[Vec<String>]) -> Vec<u8> {
        let mut out = String::new();
        for body in bodies {
            out.push_str(SEPARATOR);
            out.push('\n');
            for line in body {
                if line.trim_start_matches('>').starts_with("From ") {
                    out.push('>');
                }
                out.push_str(line);
                out.push('\n');
            }
            out.push('\n');
        }
        out.into_bytes()
    }

    fn read_all(bytes: &[u8], offset: u64) -> Vec<MboxMessage> {
        let mut reader = MboxReader::new(bytes, offset, MboxBounds::DEFAULT);
        std::iter::from_fn(|| reader.next_message().unwrap()).collect()
    }

    /// A line longer than the line bound whose kept start ends like a separator is a line of its message, not the
    /// start of the next.
    #[test]
    fn a_cut_line_is_never_a_separator() {
        let stream = format!("{SEPARATOR}\nbody\n\n{SEPARATOR} and more words on one long line\nlast\n\n{SEPARATOR}\nsecond\n");
        let mut reader = MboxReader::new(stream.as_bytes(), 0, MboxBounds { line: SEPARATOR.len() + 1, ..MboxBounds::DEFAULT });
        let messages: Vec<MboxMessage> = std::iter::from_fn(|| reader.next_message().unwrap()).collect();
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert!(messages[0].oversized);
    }

    /// The messages of a stretch, each at the offset of its separator, `>From ` restored, the separator dropped.
    #[test]
    fn a_stretch_gives_each_message_at_its_offset() {
        let first = format!("{SEPARATOR}\nSubject: a\n\n>From here\n\n");
        let stretch = format!("junk before\n{first}{SEPARATOR}\nSubject: b\n\nbody\n");
        let messages: Vec<_> = mbox_messages(stretch.as_bytes()).into_iter().map(|(at, message)| (at, message.raw, message.oversized)).collect();
        assert_eq!(messages, vec![(12, b"Subject: a\n\nFrom here\n".to_vec(), false), (12 + first.len() as u64, b"Subject: b\n\nbody\n".to_vec(), false)]);
    }

    /// An offset that would pass its scale is an error, never a wrapped offset.
    #[test]
    fn an_offset_past_its_scale_is_an_error() {
        let mut reader = MboxReader::new(&b"From x\n"[..], u64::MAX - 1, MboxBounds::DEFAULT);
        assert!(reader.next_message().is_err());
    }

    fn line() -> impl Strategy<Value = String> {
        prop_oneof![
            "[a-z ]{0,12}",
            Just(SEPARATOR.to_owned()),
            Just(format!(">{SEPARATOR}")),
            Just(format!(">>{SEPARATOR}")),
            Just(String::new()),
        ]
    }

    #[test]
    fn a_message_over_the_bound_is_passed_over_whole() {
        let bytes = write_mboxrd(&[vec!["x".repeat(50)], vec!["small".into()]]);
        let mut reader = MboxReader::new(&bytes[..], 0, MboxBounds { message: 20, line: 1024 });
        let first = reader.next_message().unwrap().unwrap();
        assert!(first.oversized && first.raw.is_empty());
        assert_eq!(reader.next_message().unwrap().unwrap().raw, b"small\n");
    }

    #[test]
    fn an_empty_message_reads_as_no_bytes() {
        let read = read_all(&write_mboxrd(&[vec![], vec!["a".into()]]), 0);
        assert_eq!(read.iter().map(|m| m.raw.as_slice()).collect::<Vec<_>>(), vec![&b""[..], &b"a\n"[..]]);
    }

    proptest! {
        /// A message whose body holds `From ` lines (escaped as mboxrd writes them) is read whole, each line as written.
        #[test]
        fn a_message_with_an_escaped_from_line_is_read_whole(bodies in proptest::collection::vec(proptest::collection::vec(line(), 0..6), 1..5)) {
            let read = read_all(&write_mboxrd(&bodies), 0);
            prop_assert_eq!(read.len(), bodies.len());
            for (message, body) in read.iter().zip(&bodies) {
                let expected: String = body.iter().map(|l| format!("{l}\n")).collect();
                prop_assert_eq!(String::from_utf8_lossy(&message.raw), expected);
            }
        }

        /// Reading some messages, then going on from the resume offset in a new reader, gives every message exactly
        /// once, in order.
        #[test]
        fn a_resumed_read_gives_no_message_twice(bodies in proptest::collection::vec(proptest::collection::vec(line(), 0..4), 1..6), first in 0usize..6) {
            let bytes = write_mboxrd(&bodies);
            let mut reader = MboxReader::new(&bytes[..], 0, MboxBounds::DEFAULT);
            let mut got: Vec<MboxMessage> = (0..first).map_while(|_| reader.next_message().unwrap()).collect();
            let offset = reader.resume_offset();
            got.extend(read_all(&bytes[offset as usize..], offset));
            prop_assert_eq!(got, read_all(&bytes, 0));
        }
    }
}
