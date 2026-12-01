// PORTED FROM crates/oneiron/src/skill/call/json_tokens.rs @ fc850abbb26
//! The streaming check of a callable skill's answer against its return contract (FIX 10149).
//!
//! The answer is read in fixed chunks and judged as the bytes pass, so no string, key or number is held whole: a
//! string streams through a UTF-8 and escape check, and a key is matched against the contract's own field names
//! byte by byte. Nesting keeps its own stack (no recursion); its depth has a ceiling in code that only keeps the
//! process alive. The answer's digest is the hash of its large bytes, which the core computes; it is not taken here.

use std::io::Read;

use serde_json::Value as JsonValue;

/// How many answer bytes one read takes: a processing chunk, never a maximum on the answer.
pub const ANSWER_CHECK_CHUNK_BYTES: usize = 8 * 1024;

/// The deepest nesting of arrays and objects an answer may open. Not a policy: it bounds the check's own stack.
pub const ANSWER_NESTING_CEILING: usize = 65_536;

/// Whether an answer that is JSON lies within its return contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerFit {
    Within,
    Outside,
}

/// Why an answer could not be judged.
#[derive(Debug)]
pub enum AnswerFault {
    /// The reader failed.
    Read(std::io::Error),
    /// The bytes are no JSON.
    NotJson,
    /// The answer nests deeper than [`ANSWER_NESTING_CEILING`].
    NestingPastCeiling,
}

/// Reads `reader` once to its end and judges it against `shape` as [`crate::callable::matches_shape`] judges a parsed
/// value: `Within` when it is JSON within the contract, `Outside` when it is JSON outside it.
pub fn check_answer(reader: impl Read, shape: &JsonValue) -> Result<AnswerFit, AnswerFault> {
    let mut checker = Checker {
        input: Input { inner: reader, chunk: vec![0; ANSWER_CHECK_CHUNK_BYTES], at: 0, end: 0 },
        stack: Vec::new(),
    };
    checker.run(shape).map(|matched| if matched { AnswerFit::Within } else { AnswerFit::Outside })
}

type Step<T> = Result<T, AnswerFault>;

/// The answer, read a chunk at a time.
struct Input<R> {
    inner: R,
    chunk: Vec<u8>,
    at: usize,
    end: usize,
}

impl<R: Read> Input<R> {
    fn peek(&mut self) -> Step<Option<u8>> {
        if self.at == self.end {
            self.end = loop {
                match self.inner.read(&mut self.chunk) {
                    Ok(read) => break read,
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(error) => return Err(AnswerFault::Read(error)),
                }
            };
            self.at = 0;
            if self.end == 0 {
                return Ok(None);
            }
        }
        Ok(Some(self.chunk[self.at]))
    }

    fn next(&mut self) -> Step<Option<u8>> {
        let byte = self.peek()?;
        if byte.is_some() {
            self.at += 1;
        }
        Ok(byte)
    }

    fn byte(&mut self) -> Step<u8> {
        self.next()?.ok_or(AnswerFault::NotJson)
    }

    fn skip_space(&mut self) -> Step<()> {
        while matches!(self.peek()?, Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
        Ok(())
    }

    /// The first byte after any space.
    fn token(&mut self) -> Step<u8> {
        self.skip_space()?;
        self.byte()
    }

    fn literal(&mut self, rest: &[u8]) -> Step<()> {
        for expected in rest {
            if self.byte()? != *expected {
                return Err(AnswerFault::NotJson);
            }
        }
        Ok(())
    }

    /// One number after its first byte; whether it reads as an integer as the parser that judged answers before
    /// read one (`-0`, a fraction, an exponent or a value past 64 bits is not).
    fn number(&mut self, first: u8) -> Step<bool> {
        let negative = first == b'-';
        let lead = if negative { self.byte()? } else { first };
        let mut significand = match lead {
            b'0' => {
                if matches!(self.peek()?, Some(b'0'..=b'9')) {
                    return Err(AnswerFault::NotJson);
                }
                Some(0_u64)
            }
            b'1'..=b'9' => Some(u64::from(lead - b'0')),
            _ => return Err(AnswerFault::NotJson),
        };
        while let Some(digit @ b'0'..=b'9') = self.peek()? {
            self.at += 1;
            significand = significand
                .and_then(|value| value.checked_mul(10))
                .and_then(|value| value.checked_add(u64::from(digit - b'0')));
        }
        let mut integer = significand.is_some();
        if self.peek()? == Some(b'.') {
            self.at += 1;
            self.digits()?;
            integer = false;
        }
        if matches!(self.peek()?, Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.peek()?, Some(b'+' | b'-')) {
                self.at += 1;
            }
            self.digits()?;
            integer = false;
        }
        if negative {
            integer &= significand.is_some_and(|value| (1..=(1 << 63)).contains(&value));
        }
        Ok(integer)
    }

    /// One or more digits.
    fn digits(&mut self) -> Step<()> {
        if !matches!(self.byte()?, b'0'..=b'9') {
            return Err(AnswerFault::NotJson);
        }
        while matches!(self.peek()?, Some(b'0'..=b'9')) {
            self.at += 1;
        }
        Ok(())
    }

    /// One string after its opening quote, its decoded bytes handed to `text` as they pass. A `strict` string is
    /// checked as text (UTF-8 and paired surrogate escapes), as a judged value or key is; one read through is
    /// checked for its grammar only.
    fn string(&mut self, strict: bool, mut text: impl FnMut(&[u8])) -> Step<()> {
        let mut utf8 = Utf8::default();
        loop {
            let byte = self.byte()?;
            if utf8.pending > 0 {
                if !(utf8.low..=utf8.high).contains(&byte) {
                    return Err(AnswerFault::NotJson);
                }
                utf8.pending -= 1;
                (utf8.low, utf8.high) = (0x80, 0xBF);
                text(&[byte]);
                continue;
            }
            match byte {
                b'"' => return Ok(()),
                b'\\' => {
                    if let Some(decoded) = self.escape(strict)? {
                        text(decoded.encode_utf8(&mut [0; 4]).as_bytes());
                    }
                }
                0x00..=0x1F => return Err(AnswerFault::NotJson),
                0x80..=0xFF if strict => {
                    utf8.lead(byte)?;
                    text(&[byte]);
                }
                _ => text(&[byte]),
            }
        }
    }

    /// One escape after its backslash, decoded when `strict`.
    fn escape(&mut self, strict: bool) -> Step<Option<char>> {
        let decoded = match self.byte()? {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let unit = self.hex4()?;
                if !strict {
                    return Ok(None);
                }
                let point = match unit {
                    0xDC00..=0xDFFF => return Err(AnswerFault::NotJson),
                    0xD800..=0xDBFF => {
                        self.literal(b"\\u")?;
                        let low = self.hex4()?;
                        if !(0xDC00..=0xDFFF).contains(&low) {
                            return Err(AnswerFault::NotJson);
                        }
                        0x1_0000 + ((unit - 0xD800) << 10) + (low - 0xDC00)
                    }
                    _ => unit,
                };
                char::from_u32(point).ok_or(AnswerFault::NotJson)?
            }
            _ => return Err(AnswerFault::NotJson),
        };
        Ok(Some(decoded))
    }

    fn hex4(&mut self) -> Step<u32> {
        let mut unit = 0;
        for _ in 0..4 {
            let digit = char::from(self.byte()?).to_digit(16).ok_or(AnswerFault::NotJson)?;
            unit = unit * 16 + digit;
        }
        Ok(unit)
    }

    /// One object key after any space, then its colon: the index of the contract field it names, when `names` is
    /// the object's field table.
    fn key(&mut self, first: Option<u8>, strict: bool, names: Option<&[(&str, &JsonValue)]>) -> Step<Option<usize>> {
        let quote = match first {
            Some(byte) => byte,
            None => self.token()?,
        };
        if quote != b'"' {
            return Err(AnswerFault::NotJson);
        }
        let mut prefix = names.map(|names| Prefix { low: 0, high: names.len(), len: 0 });
        self.string(strict, |bytes| {
            if let (Some(prefix), Some(names)) = (prefix.as_mut(), names) {
                for byte in bytes {
                    prefix.feed(names, *byte);
                }
            }
        })?;
        if self.token()? != b':' {
            return Err(AnswerFault::NotJson);
        }
        Ok(prefix.zip(names).and_then(|(prefix, names)| prefix.found(names)))
    }
}

/// The continuation bytes a UTF-8 sequence still owes, and the range the next one must fall in.
#[derive(Default)]
struct Utf8 {
    pending: u8,
    low: u8,
    high: u8,
}

impl Utf8 {
    fn lead(&mut self, byte: u8) -> Step<()> {
        (self.pending, self.low, self.high) = match byte {
            0xC2..=0xDF => (1, 0x80, 0xBF),
            0xE0 => (2, 0xA0, 0xBF),
            0xE1..=0xEC | 0xEE..=0xEF => (2, 0x80, 0xBF),
            0xED => (2, 0x80, 0x9F),
            0xF0 => (3, 0x90, 0xBF),
            0xF1..=0xF3 => (3, 0x80, 0xBF),
            0xF4 => (3, 0x80, 0x8F),
            _ => return Err(AnswerFault::NotJson),
        };
        Ok(())
    }
}

/// The run of byte-sorted field names that still share a key's bytes so far: each byte narrows it by two binary
/// searches, so a key costs its length times the log of the field count.
#[derive(Clone, Copy)]
struct Prefix {
    low: usize,
    high: usize,
    len: usize,
}

impl Prefix {
    fn feed(&mut self, names: &[(&str, &JsonValue)], byte: u8) {
        let at = self.len;
        let run = &names[self.low..self.high];
        let start = run.partition_point(|(name, _)| name.as_bytes().get(at).is_none_or(|b| *b < byte));
        let end = run.partition_point(|(name, _)| name.as_bytes().get(at).is_none_or(|b| *b <= byte));
        self.high = self.low + end;
        self.low += start;
        self.len += 1;
    }

    fn found(self, names: &[(&str, &JsonValue)]) -> Option<usize> {
        (self.low < self.high && names[self.low].0.len() == self.len).then_some(self.low)
    }
}

/// An open array or object.
struct Frame<'s> {
    members: Members<'s>,
    /// Whether everything read in it so far is within its contract.
    matched: bool,
    /// Whether no member has been read yet.
    first: bool,
    /// Whether it is judged against a contract, its keys checked as text, rather than read through.
    judged: bool,
}

enum Members<'s> {
    /// Each item against one shape; `None` reads it through.
    Array(Option<&'s JsonValue>),
    /// The contract's fields sorted by bytes, which of them were seen, and how many are still unseen.
    Fields { names: Vec<(&'s str, &'s JsonValue)>, seen: Vec<bool>, unseen: usize },
    /// Any keys, each value read through.
    AnyKeys,
}

impl<'s> Frame<'s> {
    fn object(shape: Option<&'s JsonValue>) -> Self {
        let members = match shape {
            Some(JsonValue::Object(fields)) => {
                let mut names: Vec<(&str, &JsonValue)> =
                    fields.iter().map(|(name, kind)| (name.as_str(), kind)).collect();
                names.sort_unstable_by(|left, right| left.0.cmp(right.0));
                Members::Fields { seen: vec![false; names.len()], unseen: names.len(), names }
            }
            _ => Members::AnyKeys,
        };
        Self {
            members,
            matched: shape.is_none_or(|shape| shape.is_object() || is_kind(shape, "object")),
            first: true,
            judged: shape.is_some(),
        }
    }

    fn array(shape: Option<&'s JsonValue>) -> Self {
        let item = match shape {
            Some(JsonValue::Array(items)) if items.len() == 1 => Some(&items[0]),
            _ => None,
        };
        Self {
            members: Members::Array(item),
            matched: shape.is_none_or(|shape| item.is_some() || is_kind(shape, "array")),
            first: true,
            judged: shape.is_some(),
        }
    }
}

fn is_kind(shape: &JsonValue, name: &str) -> bool {
    matches!(shape, JsonValue::String(kind) if kind == name)
}

/// Whether a scalar of kind `name` is within `shape`; anything is within a value read through.
fn kind(shape: Option<&JsonValue>, name: &str) -> bool {
    shape.is_none_or(|shape| is_kind(shape, name))
}

struct Checker<'s, R> {
    input: Input<R>,
    stack: Vec<Frame<'s>>,
}

impl<'s, R: Read> Checker<'s, R> {
    fn run(&mut self, shape: &'s JsonValue) -> Step<bool> {
        let mut done = self.value(None, Some(shape))?;
        loop {
            if let Some(matched) = done.take() {
                let Some(frame) = self.stack.last_mut() else {
                    // The answer is one value, then only space.
                    self.input.skip_space()?;
                    return match self.input.next()? {
                        None => Ok(matched),
                        Some(_) => Err(AnswerFault::NotJson),
                    };
                };
                frame.matched &= matched;
            }
            done = self.step()?;
        }
    }

    /// The open container reads its next member, or closes.
    fn step(&mut self) -> Step<Option<bool>> {
        let byte = self.input.token()?;
        let frame = self.stack.last_mut().ok_or(AnswerFault::NotJson)?;
        let close = match frame.members {
            Members::Array(_) => b']',
            Members::Fields { .. } | Members::AnyKeys => b'}',
        };
        if byte == close {
            return self.close().map(Some);
        }
        if frame.first {
            frame.first = false;
            self.member(Some(byte))
        } else if byte == b',' {
            self.member(None)
        } else {
            Err(AnswerFault::NotJson)
        }
    }

    /// One member of the open container; `first` is its first byte when the container already read it.
    fn member(&mut self, first: Option<u8>) -> Step<Option<bool>> {
        let frame = self.stack.last_mut().ok_or(AnswerFault::NotJson)?;
        let (child, value_first) = match &mut frame.members {
            Members::Array(item) => (*item, first),
            Members::Fields { names, seen, unseen } => match self.input.key(first, true, Some(names.as_slice()))? {
                Some(at) => {
                    if !seen[at] {
                        seen[at] = true;
                        *unseen -= 1;
                    }
                    (Some(names[at].1), None)
                }
                None => {
                    // A field outside the contract: the object is outside it, and the value is still read to
                    // its end.
                    frame.matched = false;
                    (None, None)
                }
            },
            Members::AnyKeys => {
                self.input.key(first, frame.judged, None)?;
                (None, None)
            }
        };
        self.value(value_first, child)
    }

    /// One value; `first` is its first byte when already read. A scalar is judged at once; a container opens a
    /// frame and is judged at its close.
    fn value(&mut self, first: Option<u8>, shape: Option<&'s JsonValue>) -> Step<Option<bool>> {
        let byte = match first {
            Some(byte) => byte,
            None => self.input.token()?,
        };
        let matched = match byte {
            b'{' => return self.open(Frame::object(shape)),
            b'[' => return self.open(Frame::array(shape)),
            b'"' => {
                self.input.string(shape.is_some(), |_| {})?;
                kind(shape, "string")
            }
            b'-' | b'0'..=b'9' => {
                let integer = self.input.number(byte)?;
                kind(shape, "number") || (integer && kind(shape, "integer"))
            }
            b't' => {
                self.input.literal(b"rue")?;
                kind(shape, "boolean")
            }
            b'f' => {
                self.input.literal(b"alse")?;
                kind(shape, "boolean")
            }
            b'n' => {
                self.input.literal(b"ull")?;
                kind(shape, "null")
            }
            _ => return Err(AnswerFault::NotJson),
        };
        Ok(Some(matched))
    }

    fn open(&mut self, frame: Frame<'s>) -> Step<Option<bool>> {
        if self.stack.len() >= ANSWER_NESTING_CEILING {
            return Err(AnswerFault::NestingPastCeiling);
        }
        self.stack.push(frame);
        Ok(None)
    }

    fn close(&mut self) -> Step<bool> {
        let frame = self.stack.pop().ok_or(AnswerFault::NotJson)?;
        Ok(match frame.members {
            Members::Fields { unseen, .. } => frame.matched && unseen == 0,
            Members::Array(_) | Members::AnyKeys => frame.matched,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::callable::matches_shape;
    use serde_json::json;

    fn check(bytes: &[u8], shape: &JsonValue) -> Result<AnswerFit, AnswerFault> {
        check_answer(bytes, shape)
    }

    /// A reader that hands one byte per read, so every token crosses a chunk edge.
    struct ByteAtATime<'a>(&'a [u8]);
    impl Read for ByteAtATime<'_> {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            let Some((first, rest)) = self.0.split_first() else { return Ok(0) };
            out[0] = *first;
            self.0 = rest;
            Ok(1)
        }
    }

    /// The streaming check judges as `matches_shape` judges the parsed value, chunked or whole (FIX 10149).
    #[test]
    fn streaming_check_agrees_with_matches_shape() {
        let shape = json!({"name": "string", "count": "integer", "tags": ["string"], "any": "object", "n": "null"});
        let answers = [
            json!({"name": "a", "count": 3, "tags": ["x", "y"], "any": {"k": [1, {"z": true}]}, "n": null}),
            json!({"name": "a", "count": 3.5, "tags": [], "any": {}, "n": null}),
            json!({"name": "a", "count": -0.0, "tags": [], "any": {}, "n": null}),
            json!({"name": "a", "count": 18446744073709551615_u64, "tags": [], "any": {}, "n": null}),
            json!({"name": "a", "count": -9223372036854775808_i64, "tags": [], "any": {}, "n": null}),
            json!({"name": "a", "count": 1, "tags": [1], "any": {}, "n": null}),
            json!({"name": "a", "count": 1, "tags": [], "any": {}}),
            json!({"name": "a", "count": 1, "tags": [], "any": {}, "n": null, "extra": 1}),
            json!({"nam": "a", "count": 1, "tags": [], "any": {}, "n": null}),
            json!([1, 2]),
        ];
        for answer in &answers {
            let bytes = serde_json::to_vec(answer).unwrap();
            let expected = if matches_shape(answer, &shape) { AnswerFit::Within } else { AnswerFit::Outside };
            assert_eq!(check(&bytes, &shape).unwrap(), expected, "{answer}");
            assert_eq!(check_answer(ByteAtATime(&bytes), &shape).unwrap(), expected, "{answer}");
        }
    }

    #[test]
    fn integer_kind_follows_the_old_parser() {
        let shape = json!("integer");
        assert_eq!(check(b"-0", &shape).unwrap(), AnswerFit::Outside);
        assert_eq!(check(b"18446744073709551615", &shape).unwrap(), AnswerFit::Within);
        assert_eq!(check(b"18446744073709551616", &shape).unwrap(), AnswerFit::Outside);
        assert_eq!(check(b"-9223372036854775808", &shape).unwrap(), AnswerFit::Within);
        assert_eq!(check(b"-9223372036854775809", &shape).unwrap(), AnswerFit::Outside);
        assert_eq!(check(b"1e2", &shape).unwrap(), AnswerFit::Outside);
        assert_eq!(check(b"1e2", &json!("number")).unwrap(), AnswerFit::Within);
    }

    #[test]
    fn bytes_that_are_no_json_are_refused() {
        let shape = json!("string");
        for bad in [&b"01"[..], b"\"\x01\"", b"\"\\x\"", b"\"\\udc00\"", b"\"\\ud800\\u0041\"", b"\"\xc0\xaf\"", b"\"a\" x", b"", b"[1,]", b"{\"a\" 1}", b"tru"] {
            assert!(matches!(check(bad, &shape), Err(AnswerFault::NotJson)), "{bad:?}");
        }
        // A string read through (no contract) is checked for its grammar only, as before.
        assert_eq!(check(b"{\"k\": \"\xff\"}", &json!("object")).unwrap(), AnswerFit::Within);
    }

    #[test]
    fn a_contract_key_is_judged_after_its_escapes() {
        let shape = json!({"na\u{e9}me": "string"});
        assert_eq!(check(br#"{"na\u00e9me": "x"}"#, &shape).unwrap(), AnswerFit::Within);
        assert_eq!(check(br#"{"na\u00e9me": "x", "na\u00e9me": "y"}"#, &shape).unwrap(), AnswerFit::Within);
    }

    /// Nesting is walked on the check's own stack; past the ceiling it is refused by name, not by a crash.
    #[test]
    fn nesting_past_the_ceiling_is_refused_by_name() {
        let deep = ANSWER_NESTING_CEILING;
        let within = [vec![b'['; deep], vec![b']'; deep]].concat();
        assert_eq!(check(&within, &json!("array")).unwrap(), AnswerFit::Within);
        let past = [vec![b'['; deep + 1], vec![b']'; deep + 1]].concat();
        assert!(matches!(check(&past, &json!("array")), Err(AnswerFault::NestingPastCeiling)));
    }
}
