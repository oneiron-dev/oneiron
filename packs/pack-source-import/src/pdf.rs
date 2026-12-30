//! A bounded reader for plain and FlateDecode PDF content streams, in file order. This is
//! text extraction, not rendering: no font programs, external files, actions or OCR.

use std::collections::{BTreeMap, BTreeSet};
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
    let objects = file.objects()?;
    let pages = objects.page_contents()?;
    let mut streams = Vec::new();
    for (&id, &(generation, ref object)) in &objects.latest {
        if let Object::Stream(stream) = object
            && !stream.skip
            && (pages.is_empty() || pages.contains(&(id, generation)) || stream.form)
        {
            streams.push(stream);
        }
    }
    streams.sort_unstable_by_key(|stream| stream.order);
    let mut left = DECODED_BYTES.min(note_bytes);
    let mut text = String::new();
    for stream in streams {
        let data = stream.data(&objects)?;
        let cap = STREAM_BYTES.min(left);
        let decoded;
        let content = if stream.flate {
            decoded = inflate(data, cap)?;
            &decoded[..]
        } else {
            data
        };
        if content.len() > cap {
            return Err(OverLimit);
        }
        left -= content.len();
        if content.windows(2).any(|w| w == b"BT") {
            let before = text.len();
            if let Err(error) = content_text(content, &mut text) {
                // Without explicit page references (e.g. a compressed page tree), an untyped
                // binary stream can look like content. Never keep a prefix from such a stream.
                if !pages.is_empty() || stream.form {
                    return Err(error);
                }
                text.truncate(before);
            }
            if text.len() > DECODED_BYTES.min(note_bytes) {
                return Err(OverLimit);
            }
        }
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

type Reference = (usize, usize);

#[derive(Default)]
struct Objects<'a> {
    // Key by object number so a new revision replaces even a different generation or kind.
    latest: BTreeMap<usize, (usize, Object<'a>)>,
    forward: Option<BTreeMap<Reference, usize>>,
}

enum Object<'a> {
    Integer(usize),
    Page(Tokens<'a>),
    Array(Tokens<'a>),
    Stream(Stream<'a>),
    Other,
}

impl Objects<'_> {
    fn get(&self, (id, generation): Reference) -> Option<&Object<'_>> {
        let (current, object) = self.latest.get(&id)?;
        (*current == generation).then_some(object)
    }

    fn page_contents(&self) -> Result<BTreeSet<Reference>> {
        let mut refs = BTreeSet::new();
        for (_, object) in self.latest.values() {
            if let Object::Page(input) = object {
                input.references(&mut refs)?;
            }
        }
        // Contents can name a stream, an array of streams, or an indirect array.
        for id in refs.clone() {
            if let Some(Object::Array(input)) = self.get(id) {
                input.references(&mut refs)?;
            }
        }
        Ok(refs)
    }

    fn length(&mut self, id: Reference, rest: &[u8]) -> Result<Option<usize>> {
        if let Some(Object::Integer(size)) = self.get(id) {
            return Ok(Some(*size));
        }
        // A forward length often follows its stream. Look ahead once, not once per stream.
        // These are only hints for advancing the cursor: the token walk must confirm the
        // integer object before we decode, since a string or a stream can mimic a header.
        if self.forward.is_none() {
            let mut sizes = BTreeMap::new();
            let mut prev = [b"".as_slice(); 4];
            for word in rest.split(|&b| space(b)).filter(|s| !s.is_empty()) {
                if word == b"endobj"
                    && prev[2] == b"obj"
                    && let (Ok(n), Ok(g), Ok(size)) =
                        (number(prev[0]), number(prev[1]), number(prev[3]))
                {
                    sizes.insert((n, g), size);
                    if sizes.len() > OBJECTS {
                        return Err(OverLimit);
                    }
                }
                prev = [prev[1], prev[2], prev[3], word];
            }
            self.forward = Some(sizes);
        }
        Ok(self
            .forward
            .as_ref()
            .and_then(|sizes| sizes.get(&id))
            .copied())
    }
}

#[derive(Default)]
struct Stream<'a> {
    order: usize,
    bytes: &'a [u8],
    indirect: Option<Reference>,
    flate: bool,
    skip: bool,
    form: bool,
}

impl<'a> Stream<'a> {
    fn data(&self, objects: &Objects<'_>) -> Result<&'a [u8]> {
        let Some(id) = self.indirect else {
            return Ok(self.bytes);
        };
        let Some(Object::Integer(size)) = objects.get(id) else {
            return Err(Unreadable);
        };
        let (data, rest) = self.bytes.split_at_checked(*size).ok_or(Unreadable)?;
        if !rest.iter().copied().all(space) {
            return Err(Unreadable);
        }
        Ok(data)
    }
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

    fn objects(mut self) -> Result<Objects<'a>> {
        let mut objects = Objects::default();
        let mut count = 0;
        let mut streams = 0;
        let mut xref = false;
        loop {
            let token = self.next()?;
            match token {
                b"" => break,
                b"xref" | b"trailer" => {
                    xref = true;
                    continue;
                }
                b"startxref" => {
                    number(self.next()?)?;
                    // %%EOF is a comment. Another section can follow, even on a linearized file.
                    xref = false;
                    continue;
                }
                _ if xref => continue,
                _ => {}
            }
            count += 1;
            if count > OBJECTS {
                return Err(OverLimit);
            }
            let id = number(token)?;
            let generation = number(self.next()?)?;
            if id == 0 || generation > 65535 || self.next()? != b"obj" {
                return Err(Unreadable);
            }
            let object = self.object(&mut objects, count)?;
            if matches!(object, Object::Stream(_)) {
                streams += 1;
                if streams > STREAMS {
                    return Err(OverLimit);
                }
            }
            objects.latest.insert(id, (generation, object));
        }
        if count == 0 {
            return Err(Unreadable);
        }
        Ok(objects)
    }

    fn references(mut self, refs: &mut BTreeSet<Reference>) -> Result<()> {
        let mut token = self.next()?;
        let array = token == b"[";
        if array {
            token = self.next()?;
        }
        while token != b"]" && token != b"null" {
            let id = (number(token)?, number(self.next()?)?);
            if self.next()? != b"R" {
                return Err(Unreadable);
            }
            refs.insert(id);
            if refs.len() > OBJECTS {
                return Err(OverLimit);
            }
            if !array {
                break;
            }
            token = self.next()?;
        }
        Ok(())
    }

    fn object(&mut self, objects: &mut Objects<'a>, order: usize) -> Result<Object<'a>> {
        let start = *self;
        let mut depth = 0usize;
        let mut length = None;
        let mut stream = Stream {
            order,
            ..Stream::default()
        };
        let mut page = false;
        let mut contents = None;
        let mut object = Object::Other;
        let mut previous = b"".as_slice();
        loop {
            let token = self.next()?;
            match token {
                b"" | b"obj" | b"endstream" => return Err(Unreadable),
                b"endobj" if depth == 0 && !previous.is_empty() => {
                    if page && let Some(input) = contents {
                        return Ok(Object::Page(input));
                    }
                    return Ok(object);
                }
                b"endobj" => return Err(Unreadable),
                b"[" if previous.is_empty() => object = Object::Array(start),
                b"<<" => depth += 1,
                b">>" => depth = depth.checked_sub(1).ok_or(Unreadable)?,
                b"/Contents" if depth == 1 => contents = Some(*self),
                b"/Length" if depth == 1 => {
                    let size = number(self.next()?)?;
                    let mut probe = *self;
                    if let Ok(generation) = number(probe.next()?)
                        && probe.next()? == b"R"
                    {
                        *self = probe;
                        stream.indirect = Some((size, generation));
                    } else {
                        length = Some(size);
                    }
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
                b"/Type" if depth == 1 => {
                    let kind = self.next()?;
                    page = kind == b"/Page";
                    stream.skip |= kind != b"/XObject";
                }
                b"/Subtype" if depth == 1 => {
                    stream.form = self.next()? == b"/Form";
                    stream.skip |= !stream.form;
                }
                b"/Length1" | b"/F" if depth == 1 => stream.skip = true,
                b"stream" => {
                    if depth != 0 || previous != b">>" {
                        return Err(Unreadable);
                    }
                    let size = match stream.indirect {
                        Some(id) => objects.length(id, self.0)?,
                        None => Some(length.ok_or(Unreadable)?),
                    };
                    stream.bytes = self.data(size, stream.indirect.is_some())?;
                    return Ok(Object::Stream(stream));
                }
                _ if previous.is_empty() => {
                    let mut probe = *self;
                    if let Ok(size) = number(token)
                        && probe.next()? == b"endobj"
                    {
                        *self = probe;
                        return Ok(Object::Integer(size));
                    }
                }
                _ => {}
            }
            previous = token;
        }
    }

    fn data(&mut self, size: Option<usize>, indirect: bool) -> Result<&'a [u8]> {
        let bytes = self
            .0
            .strip_prefix(b"\r\n")
            .or_else(|| self.0.strip_prefix(b"\n"))
            .ok_or(Unreadable)?;
        if let Some((data, rest)) = size.and_then(|len| bytes.split_at_checked(len)) {
            let mut tail = Tokens(rest);
            if matches!(tail.next(), Ok(b"endstream")) && tail.next()? == b"endobj" {
                *self = tail;
                return Ok(data);
            }
        }
        if !indirect {
            return Err(Unreadable);
        }
        // No usable hint (a comment in a forward object, or a different revision's length).
        // Advance to the next object without stripping CR. Stream::data uses the verified size.
        for (end, _) in bytes
            .windows(10)
            .enumerate()
            .filter(|(_, w)| *w == b"\nendstream")
        {
            let mut tail = Tokens(&bytes[end + 1..]);
            if tail.next()? == b"endstream" && tail.next()? == b"endobj" {
                *self = tail;
                return Ok(&bytes[..end]);
            }
        }
        Err(Unreadable)
    }

    fn inline_image(&mut self) -> Result<()> {
        loop {
            match self.next()? {
                b"ID" => break,
                b"" => return Err(Unreadable),
                _ => {}
            }
        }
        // ID and EI are separated from the binary samples by whitespace. Nothing in between
        // is a string, a hex digit or a text operator.
        for (i, w) in self.0.windows(3).enumerate() {
            if space(w[0]) && &w[1..] == b"EI" && self.0.get(i + 3).is_none_or(|&b| space(b)) {
                self.0 = &self.0[i + 3..];
                return Ok(());
            }
        }
        Err(Unreadable)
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
            b"BI" if !array => input.inline_image()?,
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
            // Arrays also occur in marked-content property lists, e.g. /Attached [/Bottom].
            _ if array => continue,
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

#[cfg(test)]
#[test]
fn pdf_reader_handles_incremental_linearized_indirect_length_and_bdc_inline_images() {
    let mut pdf = b"%PDF-1.7\n8 0 obj << /Linearized 1 /L 0876 /O 3 /N 1 >> endobj\n\
        xref\n8 1\n0000000009 00000 n \n\
        trailer\n<< /Size 9 /Root 1 0 R /Prev 0670 >>\nstartxref\n0\n%%EOF\n\
        1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
        2 0 obj << /Type /Pages /Count 1 /Kids [3 0 R] >> endobj\n\
        3 0 obj\n<< /Type /Page /Parent 2 0 R /Contents [4 0 R 5 0 R] >>\nendobj\n\
        4 0 obj\n<< /Length 21 >>\nstream\nBT (superseded) Tj ET\nendstream\nendobj\n\
        5 0 obj\n<< /Length 139 >>\nstream\n\
        BT /Artifact << /Attached [/Bottom] /Type /Pagination >> BDC (bottom) Tj EMC ET\n\
        BI /W 3 /H 1 /CS /G /BPC 8 ID (\xff< EI\nBT (after image) Tj ET\nendstream\nendobj\n\
        7 0 obj\n<< /N 3 /Length 23 >>\nstream\n\x00\xff BT (profile) Tj ET (\nendstream\nendobj\n\
        xref\n0 6\n0000000000 65535 f \n0000000154 00000 n \n0000000203 00000 n \n\
        0000000260 00000 n \n0000000331 00000 n \n0000000402 00000 n \n7 1\n0000000592 00000 n \n\
        trailer\n<< /Size 9 /Root 1 0 R >>\nstartxref\n62\n%%EOF\n"
        .to_vec();
    let first = extract(&pdf, INPUT_BYTES).expect("page after the first cross-reference table");
    assert!(first.contains("superseded"));
    assert!(first.contains("bottom") && first.contains("after image"));
    assert!(!first.contains("profile"));

    // Replace object 4. The last byte of the zlib checksum is CR; only the LF is a delimiter.
    pdf.extend(b"4 0 obj\n<< /Length 6 0 R /Filter /FlateDecode >>\nstream\n");
    pdf.extend([
        120, 156, 115, 10, 81, 208, 40, 74, 77, 81, 40, 74, 77, 77, 41, 214, 84, 8, 201, 82, 112,
        13, 1, 0, 63, 169, 6, 13,
    ]);
    pdf.extend(
        b"\nendstream\nendobj\n6 0 obj 28 endobj\n\
        xref\n4 1\n0000000876 00000 n \n6 1\n0000000978 00000 n \n\
        trailer\n<< /Size 9 /Root 1 0 R /Prev 62 >>\nstartxref\n996\n%%EOF",
    );
    let revised = extract(&pdf, INPUT_BYTES).expect("incremental update with forward length");
    assert!(!revised.contains("superseded"));
    assert!(revised.contains("red reeds") && revised.contains("after image"));
}
