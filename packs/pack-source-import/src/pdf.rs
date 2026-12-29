//! A bounded reader for plain and FlateDecode PDF content streams, in file order. This is
//! text extraction, not rendering: no font programs, external files, actions or OCR.

use std::io::Read;

const INPUT_BYTES: usize = 32 << 20;
const OBJECTS: usize = 16_384;
const STREAMS: usize = 2_048;
const STREAM_BYTES: usize = 4 << 20;
const DECODED_BYTES: usize = 16 << 20;

#[derive(Debug)]
pub(crate) enum Error {
    Unreadable,
    OverLimit,
    Empty,
}
use Error::{OverLimit, Unreadable};
type Result<T> = std::result::Result<T, Error>;

pub(crate) fn extract(bytes: &[u8], note_bytes: usize) -> Result<String> {
    if bytes.len() > INPUT_BYTES.min(note_bytes) {
        return Err(OverLimit);
    }
    let bytes = bytes
        .trim_ascii_end()
        .strip_suffix(b"%%EOF")
        .ok_or(Unreadable)?;
    let mut file = Tokens(bytes.strip_prefix(b"%PDF-").ok_or(Unreadable)?);
    if !matches!(file.next()?, [b'1', b'.', b'0'..=b'7'] | b"2.0") {
        return Err(Unreadable);
    }
    let mut objects = 0;
    let mut streams = 0;
    let mut left = DECODED_BYTES.min(note_bytes);
    let mut text = String::new();
    loop {
        let id = file.next()?;
        if matches!(id, b"" | b"xref" | b"trailer" | b"startxref") {
            break;
        }
        objects += 1;
        if objects > OBJECTS {
            return Err(OverLimit);
        }
        if number(id)? == 0 || number(file.next()?)? > 65535 || file.next()? != b"obj" {
            return Err(Unreadable);
        }
        let Some(stream) = file.object()? else {
            continue;
        };
        streams += 1;
        if streams > STREAMS {
            return Err(OverLimit);
        }
        if stream.skip {
            continue;
        }
        let cap = STREAM_BYTES.min(left);
        let decoded;
        let content = if stream.flate {
            decoded = inflate(stream.data, cap)?;
            &decoded[..]
        } else {
            stream.data
        };
        if content.len() > cap {
            return Err(OverLimit);
        }
        left -= content.len();
        if content.windows(2).any(|w| w == b"BT") {
            content_text(content, &mut text)?;
            if text.len() > DECODED_BYTES.min(note_bytes) {
                return Err(OverLimit);
            }
        }
    }
    if objects == 0 {
        return Err(Unreadable);
    }
    if text.trim().is_empty() {
        return Err(Error::Empty);
    }
    Ok(text)
}

fn number(token: &[u8]) -> Result<usize> {
    std::str::from_utf8(token)
        .map_err(|_| Unreadable)?
        .parse()
        .map_err(|_| Unreadable)
}

#[derive(Default)]
struct Stream<'a> {
    data: &'a [u8],
    flate: bool,
    skip: bool,
}

fn space(b: u8) -> bool {
    matches!(b, 0 | b'\t' | b'\n' | 12 | b'\r' | b' ')
}

/// Each token borrows its bytes. A string, comment or stream can never manufacture an operator
/// or object boundary. Even nested parentheses are read iteratively, not on the call stack.
#[derive(Clone, Copy)]
struct Tokens<'a>(&'a [u8]);

impl<'a> Tokens<'a> {
    fn next(&mut self) -> Result<&'a [u8]> {
        while let Some(&b) = self.0.first() {
            if b == b'%' {
                let end = self
                    .0
                    .iter()
                    .position(|c| matches!(c, b'\r' | b'\n'))
                    .unwrap_or(self.0.len());
                self.0 = &self.0[end..];
            } else if space(b) {
                self.0 = &self.0[1..];
            } else {
                break;
            }
        }
        let n = match self.0 {
            [] => return Ok(b""),
            [b'<', b'<', ..] | [b'>', b'>', ..] => 2,
            [b'(', ..] => literal_length(self.0)?,
            [b'<', ..] => self.0.iter().position(|&b| b == b'>').ok_or(Unreadable)? + 1,
            [b'[' | b']' | b'>' | b')', ..] => 1,
            bytes => bytes[1..]
                .iter()
                .position(|&b| space(b) || b"()<>[]/%".contains(&b))
                .map_or(bytes.len(), |n| n + 1),
        };
        let (token, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(token)
    }

    fn object(&mut self) -> Result<Option<Stream<'a>>> {
        let mut depth = 0usize;
        let mut length = None;
        let mut stream = Stream::default();
        let mut previous = b"".as_slice();
        loop {
            let token = self.next()?;
            match token {
                b"" | b"obj" | b"endstream" => return Err(Unreadable),
                b"endobj" if depth == 0 && !previous.is_empty() => return Ok(None),
                b"endobj" => return Err(Unreadable),
                b"<<" => depth += 1,
                b">>" => depth = depth.checked_sub(1).ok_or(Unreadable)?,
                b"/Length" if depth == 1 => {
                    let size = number(self.next()?)?;
                    let mut probe = *self;
                    let indirect = number(probe.next()?).is_ok() && probe.next()? == b"R";
                    length = Some((size, indirect));
                }
                b"/Filter" if depth == 1 => {
                    let mut filter = self.next()?;
                    if filter == b"[" {
                        filter = self.next()?;
                        stream.skip |= self.next()? != b"]";
                    }
                    stream.flate = matches!(filter, b"/FlateDecode" | b"/Fl");
                    stream.skip |= !stream.flate;
                }
                b"/Type" if depth == 1 => stream.skip |= self.next()? != b"/XObject",
                b"/Subtype" if depth == 1 => stream.skip |= self.next()? != b"/Form",
                b"/Length1" | b"/F" if depth == 1 => stream.skip = true,
                b"stream" => {
                    if depth != 0 || previous != b">>" {
                        return Err(Unreadable);
                    }
                    let (size, indirect) = length.ok_or(Unreadable)?;
                    stream.data = self.data(size, indirect)?;
                    return Ok(Some(stream));
                }
                _ => {}
            }
            previous = token;
        }
    }

    fn data(&mut self, size: usize, indirect: bool) -> Result<&'a [u8]> {
        let bytes = self
            .0
            .strip_prefix(b"\r\n")
            .or_else(|| self.0.strip_prefix(b"\n"))
            .ok_or(Unreadable)?;
        // With an indirect Length, use the line delimiter rather than treating an object id as a size.
        let len = if indirect {
            let end = bytes
                .windows(10)
                .position(|w| w == b"\nendstream")
                .ok_or(Unreadable)?;
            end - usize::from(bytes[..end].ends_with(b"\r"))
        } else {
            size
        };
        let (data, rest) = bytes.split_at_checked(len).ok_or(Unreadable)?;
        self.0 = rest;
        if self.next()? != b"endstream" || self.next()? != b"endobj" {
            return Err(Unreadable);
        }
        Ok(data)
    }
}

fn literal_length(bytes: &[u8]) -> Result<usize> {
    let mut depth = 1;
    let mut i = 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    Err(Unreadable)
}

#[derive(PartialEq, Eq)]
enum Operand {
    None,
    String,
    InArray,
    Array,
}

/// Only a string consumed by a text-showing operator contributes text. TJ's numbers adjust
/// positioning, not the characters between its strings.
fn content_text(bytes: &[u8], text: &mut String) -> Result<()> {
    let mut input = Tokens(bytes);
    let mut inside = false;
    let mut pending = String::new();
    let mut operand = Operand::None;
    loop {
        let token = input.next()?;
        let array = operand == Operand::InArray;
        match token {
            b"" if inside => return Err(Unreadable),
            b"" => return Ok(()),
            b"BT" if !inside => inside = true,
            _ if !inside => continue,
            b"BT" => return Err(Unreadable),
            b"ET" if !array => inside = false,
            b"[" if !array => {
                operand = Operand::InArray;
                pending.clear();
                continue;
            }
            b"]" if array => {
                operand = Operand::Array;
                continue;
            }
            [b'(', ..] | [b'<', ..] if token != b"<<" => {
                if !array {
                    pending.clear();
                    operand = Operand::String;
                }
                string(token, &mut pending)?;
                continue;
            }
            _ if array => {
                if !token.iter().all(|b| b"0123456789+-.".contains(b)) {
                    return Err(Unreadable);
                }
                continue;
            }
            b"Tj" | b"TJ" | b"'" | b"\"" => {
                let expected = if token == b"TJ" {
                    Operand::Array
                } else {
                    Operand::String
                };
                if operand != expected {
                    return Err(Unreadable);
                }
                if !pending.is_empty() {
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(&pending);
                }
            }
            _ => {}
        }
        operand = Operand::None;
    }
}

fn string(token: &[u8], out: &mut String) -> Result<()> {
    let inner = &token[1..token.len() - 1];
    let bytes = if token[0] == b'(' {
        literal(inner)
    } else {
        hex(inner)?
    };
    if let Some(rest) = bytes.strip_prefix(&[0xfe, 0xff]) {
        let pairs = rest.chunks_exact(2);
        if !pairs.remainder().is_empty() {
            return Err(Unreadable);
        }
        for c in char::decode_utf16(pairs.map(|p| u16::from_be_bytes([p[0], p[1]]))) {
            out.push(c.map_err(|_| Unreadable)?);
        }
    } else if let Ok(s) = std::str::from_utf8(&bytes) {
        out.push_str(s);
    } else {
        out.extend(bytes.into_iter().map(char::from));
    }
    Ok(())
}

fn hex(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut high = None;
    for b in bytes.iter().copied().filter(|&b| !space(b)) {
        let digit = char::from(b).to_digit(16).ok_or(Unreadable)? as u8;
        if let Some(first) = high.take() {
            out.push(first | digit);
        } else {
            high = Some(digit << 4);
        }
    }
    out.extend(high);
    Ok(out)
}

fn literal(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut input = bytes.iter().copied().peekable();
    while let Some(b) = input.next() {
        if b == b'\r' {
            input.next_if_eq(&b'\n');
            out.push(b'\n');
        } else if b != b'\\' {
            out.push(b);
        } else if let Some(escaped) = input.next() {
            out.push(match escaped {
                b'n' => b'\n',
                b't' => b'\t',
                b'r' => b'\r',
                b'b' => 8,
                b'f' => 12,
                b'\n' => continue,
                b'\r' => {
                    input.next_if_eq(&b'\n');
                    continue;
                }
                b'0'..=b'7' => {
                    let mut n = escaped - b'0';
                    for _ in 0..2 {
                        let Some(next) = input.next_if(|c| matches!(c, b'0'..=b'7')) else {
                            break;
                        };
                        n = (n << 3) | (next - b'0');
                    }
                    n
                }
                c => c,
            });
        }
    }
    out
}

/// FlateDecode is a zlib header, raw DEFLATE and a big-endian Adler-32. The pack's locked
/// dependency exposing flate2's Rust decoder is zip (deflate only). Supply a local header for
/// the raw payload; no archive directory, filename or size estimate from the input is trusted.
fn inflate(bytes: &[u8], cap: usize) -> Result<Vec<u8>> {
    if bytes.len() < 8
        || bytes[0] & 15 != 8
        || bytes[0] >> 4 > 7
        || bytes[1] & 32 != 0
        || u16::from_be_bytes([bytes[0], bytes[1]]) % 31 != 0
    {
        return Err(Unreadable);
    }
    let (body, checksum) = bytes.split_at(bytes.len() - 4);
    let deflate = &body[2..];
    let mut header = [0u8; 30];
    header[..4].copy_from_slice(b"PK\x03\x04");
    header[4] = 20;
    header[8] = 8;
    header[18..22].copy_from_slice(&(deflate.len() as u32).to_le_bytes());
    let mut framed = header.as_slice().chain(deflate);
    let decoder = zip::read::read_zipfile_from_stream(&mut framed)
        .map_err(|_| Unreadable)?
        .ok_or(Unreadable)?;
    let mut decoded = Vec::new();
    let read = decoder.take(cap as u64 + 1).read_to_end(&mut decoded);
    if decoded.len() > cap {
        return Err(OverLimit);
    }
    // Only the synthetic header has a zero CRC. zip 0.6.6 signals this mismatch at EOF;
    // reject every decoder error and always check the actual zlib checksum instead.
    if let Err(error) = read
        && !(error.kind() == std::io::ErrorKind::Other && error.to_string() == "Invalid checksum")
    {
        return Err(Unreadable);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &decoded {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    if checksum != ((b << 16) | a).to_be_bytes() {
        return Err(Unreadable);
    }
    Ok(decoded)
}
