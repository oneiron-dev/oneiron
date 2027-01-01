//! A bounded reader for plain and FlateDecode PDF content streams, in file order. This is
//! text extraction, not rendering: no font programs, external files, actions or OCR.

use std::borrow::Cow;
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
    let mut left = DECODED_BYTES.min(note_bytes);
    let objects = file.objects(&mut left)?;
    let pages = objects.page_contents()?;
    let strict_pages = !pages.is_empty() && !objects.has_unread_objstm;
    let mut streams = Vec::new();
    for (&id, entry) in &objects.latest {
        if let Object::Stream(stream) = &entry.object
            && !stream.skip
            && (!strict_pages || pages.contains(&(id, entry.generation)) || stream.form)
        {
            streams.push(stream);
        }
    }
    streams.sort_unstable_by_key(|stream| stream.order);
    let mut text = String::new();
    for stream in streams {
        let data = stream.data(&objects)?;
        let content = decode_stream(data, stream.flate, &mut left)?;
        if content.windows(2).any(|w| w == b"BT") {
            let before = text.len();
            if let Err(error) = content_text(&content, &mut text) {
                // Without explicit page references (e.g. a compressed page tree), an untyped
                // binary stream can look like content. Never keep a prefix from such a stream.
                if strict_pages || stream.form {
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

fn decode_stream<'a>(data: &'a [u8], flate: bool, left: &mut usize) -> Result<Cow<'a, [u8]>> {
    let cap = STREAM_BYTES.min(*left);
    if flate {
        Ok(Cow::Owned(inflate(data, cap, left)?))
    } else {
        if data.len() > cap {
            return Err(OverLimit);
        }
        *left -= data.len();
        Ok(Cow::Borrowed(data))
    }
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
    latest: BTreeMap<usize, Entry<'a>>,
    forward: Option<BTreeMap<Reference, usize>>,
    has_unread_objstm: bool,
}

struct Entry<'a> {
    order: usize,
    generation: usize,
    object: Object<'a>,
}

enum Object<'a> {
    Integer(usize),
    Page(Cow<'a, [u8]>),
    Array(Cow<'a, [u8]>),
    Stream(Stream<'a>),
    Other,
}

impl Object<'_> {
    fn into_owned<'a>(self) -> Result<Object<'a>> {
        match self {
            Self::Integer(n) => Ok(Object::Integer(n)),
            Self::Page(bytes) => Ok(Object::Page(Cow::Owned(bytes.into_owned()))),
            Self::Array(bytes) => Ok(Object::Array(Cow::Owned(bytes.into_owned()))),
            Self::Other => Ok(Object::Other),
            Self::Stream(_) => Err(Unreadable),
        }
    }
}

#[derive(Clone, Copy)]
enum IntValue {
    Direct(usize),
    Indirect(Reference),
}

impl IntValue {
    fn resolve(self, objects: &Objects<'_>) -> Option<usize> {
        match self {
            Self::Direct(n) => Some(n),
            Self::Indirect(id) => match objects.get(id) {
                Some(Object::Integer(n)) => Some(*n),
                _ => None,
            },
        }
    }

    fn is_ready(self, objects: &Objects<'_>) -> bool {
        match self {
            Self::Direct(_) => true,
            Self::Indirect(id) => matches!(objects.get(id), Some(Object::Integer(_))),
        }
    }
}

struct ObjStmMeta {
    n: Option<IntValue>,
    first: Option<IntValue>,
    unsupported: bool,
    bad_length: bool,
}

struct PendingObjStm<'a> {
    id: usize,
    order: usize,
    stream: Stream<'a>,
    meta: ObjStmMeta,
}

impl PendingObjStm<'_> {
    fn is_invalid(&self) -> bool {
        self.meta.unsupported
            || self.meta.bad_length
            || self.meta.n.is_none()
            || self.meta.first.is_none()
    }

    fn is_ready(&self, objects: &Objects<'_>) -> bool {
        self.stream
            .indirect
            .is_none_or(|ref_id| matches!(objects.get(ref_id), Some(Object::Integer(_))))
            && self.meta.n.is_some_and(|v| v.is_ready(objects))
            && self.meta.first.is_some_and(|v| v.is_ready(objects))
    }
}

struct ParsedObject<'a> {
    object: Object<'a>,
    objstm: Option<(Stream<'a>, ObjStmMeta)>,
}

impl<'a> Objects<'a> {
    fn get(&self, (id, generation): Reference) -> Option<&Object<'_>> {
        let entry = self.latest.get(&id)?;
        (entry.generation == generation).then_some(&entry.object)
    }

    fn insert(&mut self, id: usize, order: usize, generation: usize, object: Object<'a>) {
        if self
            .latest
            .get(&id)
            .is_none_or(|entry| entry.order <= order)
        {
            self.latest.insert(
                id,
                Entry {
                    order,
                    generation,
                    object,
                },
            );
        }
    }

    fn page_contents(&self) -> Result<BTreeSet<Reference>> {
        let mut refs = BTreeSet::new();
        for entry in self.latest.values() {
            if let Object::Page(input) = &entry.object {
                Tokens(input).references(&mut refs)?;
            }
        }
        // Contents can name a stream, an array of streams, or an indirect array.
        for id in refs.clone() {
            if let Some(Object::Array(input)) = self.get(id) {
                Tokens(input).references(&mut refs)?;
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

    fn try_decode_objstm(
        &mut self,
        pending: PendingObjStm<'a>,
        count: &mut usize,
        left: &mut usize,
    ) -> Result<()> {
        match self.decode_objstm(pending, count, left) {
            Ok(()) => Ok(()),
            Err(OverLimit) => Err(OverLimit),
            Err(Unreadable | Error::Empty) => {
                self.has_unread_objstm = true;
                Ok(())
            }
        }
    }

    fn decode_objstm(
        &mut self,
        pending: PendingObjStm<'a>,
        count: &mut usize,
        left: &mut usize,
    ) -> Result<()> {
        let PendingObjStm {
            id: objstm_id,
            order,
            stream,
            meta,
        } = pending;
        let n = meta.n.and_then(|v| v.resolve(self)).ok_or(Unreadable)?;
        let first = meta.first.and_then(|v| v.resolve(self)).ok_or(Unreadable)?;
        if n == 0 {
            return Err(Unreadable);
        }
        if *count > OBJECTS || n > OBJECTS - *count {
            return Err(OverLimit);
        }
        let data = stream.data(self)?;
        let decoded = decode_stream(data, stream.flate, left)?;
        if first > decoded.len() {
            return Err(Unreadable);
        }
        let mut header = Tokens(&decoded[..first]);
        let mut entries = Vec::new();
        for _ in 0..n {
            let cid = number(header.next()?)?;
            let rel = number(header.next()?)?;
            if cid == 0 || cid == objstm_id {
                return Err(Unreadable);
            }
            let start = first.checked_add(rel).ok_or(Unreadable)?;
            if start >= decoded.len() {
                return Err(Unreadable);
            }
            entries.push((cid, start));
        }
        if !header.next()?.is_empty() {
            return Err(Unreadable);
        }
        let mut parsed = Vec::with_capacity(entries.len());
        for (i, &(cid, start)) in entries.iter().enumerate() {
            let end = entries.get(i + 1).map_or(decoded.len(), |&(_, next)| next);
            if start >= end {
                return Err(Unreadable);
            }
            let mut body = Tokens(&decoded[start..end]);
            let object = body.parse_object(None, order)?.object.into_owned()?;
            if let Object::Page(ref input) = object {
                Tokens(input).references(&mut BTreeSet::new())?;
            }
            parsed.push((cid, object));
        }
        *count += n;
        for (cid, object) in parsed {
            self.insert(cid, order, 0, object);
        }
        Ok(())
    }
}

#[derive(Default, Clone, Copy)]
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

    fn objects(mut self, left: &mut usize) -> Result<Objects<'a>> {
        let mut objects = Objects::default();
        let mut pending_objstms = Vec::new();
        let mut order = 0;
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
            order += 1;
            count += 1;
            if count > OBJECTS {
                return Err(OverLimit);
            }
            let id = number(token)?;
            let generation = number(self.next()?)?;
            if id == 0 || generation > 65535 || self.next()? != b"obj" {
                return Err(Unreadable);
            }
            let ParsedObject { object, objstm } = self.parse_object(Some(&mut objects), order)?;
            if matches!(object, Object::Stream(_)) {
                streams += 1;
                if streams > STREAMS {
                    return Err(OverLimit);
                }
            }
            objects.insert(id, order, generation, object);
            if let Some((stream, meta)) = objstm {
                let pending = PendingObjStm {
                    id,
                    order,
                    stream,
                    meta,
                };
                if pending.is_invalid() {
                    objects.has_unread_objstm = true;
                } else if pending.is_ready(&objects) {
                    objects.try_decode_objstm(pending, &mut count, left)?;
                } else {
                    pending_objstms.push(pending);
                }
            }
        }
        for pending in pending_objstms {
            objects.try_decode_objstm(pending, &mut count, left)?;
        }
        if order == 0 {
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

    fn parse_object(
        &mut self,
        mut objects: Option<&mut Objects<'_>>,
        order: usize,
    ) -> Result<ParsedObject<'a>> {
        let top_level = objects.is_some();
        let end_token: &[u8] = if top_level { b"endobj" } else { b"" };
        let start = *self;
        let mut depth = 0usize;
        let mut is_dict = false;
        let mut length = None;
        let mut stream = Stream {
            order,
            ..Stream::default()
        };
        let mut page = false;
        let mut objstm = false;
        let mut objstm_n = None;
        let mut objstm_first = None;
        let mut filter_unsupported = false;
        let mut contents: Option<Tokens<'a>> = None;
        let mut object = Object::Other;
        let mut previous = b"".as_slice();
        loop {
            let token = self.next()?;
            match token {
                t if t == end_token && depth == 0 && !previous.is_empty() => {
                    let object = if is_dict
                        && page
                        && let Some(input) = contents
                    {
                        Object::Page(Cow::Borrowed(input.0))
                    } else {
                        object
                    };
                    return Ok(ParsedObject {
                        object,
                        objstm: None,
                    });
                }
                b"" | b"obj" | b"endobj" | b"endstream" => return Err(Unreadable),
                b"[" if previous.is_empty() => object = Object::Array(Cow::Borrowed(start.0)),
                b"<<" => {
                    is_dict |= previous.is_empty();
                    depth += 1;
                }
                b">>" => depth = depth.checked_sub(1).ok_or(Unreadable)?,
                b"/Contents" if depth == 1 => contents = Some(*self),
                b"/Length" if depth == 1 => match read_int_value(*self) {
                    Some(IntValue::Direct(size)) => {
                        length = Some(size);
                        stream.indirect = None;
                    }
                    Some(IntValue::Indirect(id)) => {
                        stream.indirect = Some(id);
                        length = None;
                    }
                    None => {
                        length = None;
                        stream.indirect = None;
                    }
                },
                b"/N" if depth == 1 => objstm_n = read_int_value(*self),
                b"/First" if depth == 1 => objstm_first = read_int_value(*self),
                b"/Filter" if depth == 1 => {
                    self.read_filter(&mut stream, &mut filter_unsupported)?;
                }
                b"/Type" if depth == 1 => {
                    let kind = self.next()?;
                    page = kind == b"/Page";
                    objstm = kind == b"/ObjStm";
                    stream.skip |= kind != b"/XObject";
                }
                b"/Subtype" if depth == 1 => {
                    stream.form = self.next()? == b"/Form";
                    stream.skip |= !stream.form;
                }
                b"/Length1" if depth == 1 => stream.skip = true,
                b"/F" if depth == 1 => {
                    stream.skip = true;
                    filter_unsupported = true;
                }
                b"stream" => {
                    let Some(objects) = objects.as_deref_mut() else {
                        return Err(Unreadable);
                    };
                    if depth != 0 || previous != b">>" {
                        return Err(Unreadable);
                    }
                    let meta = ObjStmMeta {
                        n: objstm_n,
                        first: objstm_first,
                        unsupported: filter_unsupported,
                        bad_length: false,
                    };
                    return self.read_stream(objects, stream, length, objstm, meta);
                }
                _ if previous.is_empty() => {
                    let mut probe = *self;
                    if let Ok(size) = number(token)
                        && probe.next()? == end_token
                    {
                        *self = probe;
                        return Ok(ParsedObject {
                            object: Object::Integer(size),
                            objstm: None,
                        });
                    }
                }
                _ => {}
            }
            previous = token;
        }
    }

    fn read_filter(
        &mut self,
        stream: &mut Stream<'a>,
        filter_unsupported: &mut bool,
    ) -> Result<()> {
        let mut filter = self.next()?;
        let mut unsupported = false;
        if filter == b"[" {
            filter = self.next()?;
            if filter == b"]" {
                stream.flate = false;
            } else {
                let mut extra = false;
                loop {
                    match self.next()? {
                        b"]" => break,
                        b"" | b"<<" | b">>" | b"endobj" | b"stream" => return Err(Unreadable),
                        _ => extra = true,
                    }
                }
                stream.flate = !extra && matches!(filter, b"/FlateDecode" | b"/Fl");
                unsupported = !stream.flate;
            }
        } else {
            stream.flate = matches!(filter, b"/FlateDecode" | b"/Fl");
            unsupported = !stream.flate;
        }
        stream.skip |= unsupported;
        *filter_unsupported |= unsupported;
        Ok(())
    }

    fn read_stream(
        &mut self,
        objects: &mut Objects<'_>,
        mut stream: Stream<'a>,
        length: Option<usize>,
        objstm: bool,
        meta: ObjStmMeta,
    ) -> Result<ParsedObject<'a>> {
        let missing_length = stream.indirect.is_none() && length.is_none();
        let size = match stream.indirect {
            Some(id) => objects.length(id, self.0)?,
            None if length.is_some() => length,
            None if objstm => None,
            None => return Err(Unreadable),
        };
        let (bytes, used_fallback) = self.data(size, stream.indirect.is_some() || objstm)?;
        stream.bytes = bytes;
        if objstm {
            stream.skip = true;
            stream.form = false;
        }
        let bad_length = missing_length || (length.is_some() && used_fallback);
        let objstm_meta = objstm.then_some((stream, ObjStmMeta { bad_length, ..meta }));
        Ok(ParsedObject {
            object: Object::Stream(stream),
            objstm: objstm_meta,
        })
    }

    fn data(&mut self, size: Option<usize>, allow_fallback: bool) -> Result<(&'a [u8], bool)> {
        let bytes = self
            .0
            .strip_prefix(b"\r\n")
            .or_else(|| self.0.strip_prefix(b"\n"))
            .ok_or(Unreadable)?;
        if let Some((data, rest)) = size.and_then(|len| bytes.split_at_checked(len)) {
            let mut tail = Tokens(rest);
            if matches!(tail.next(), Ok(b"endstream")) && matches!(tail.next(), Ok(b"endobj")) {
                *self = tail;
                return Ok((data, false));
            }
        }
        if !allow_fallback {
            return Err(Unreadable);
        }
        // No usable hint (a comment in a forward object, or a different revision's length).
        // Advance to the next object in O(N) without stripping CR; Stream::data checks the size.
        let mut scan = 0usize;
        while let Some(rel) = bytes[scan..].windows(10).position(|w| w == b"\nendstream") {
            let end = scan + rel;
            let after = end + 10;
            if !bytes.get(after).is_some_and(|&b| space(b) || b == b'%') {
                scan = after;
                continue;
            }
            let pos = skip_ws_and_comments(bytes, after);
            if bytes[pos..].starts_with(b"endobj")
                && bytes.get(pos + 6).is_none_or(|&b| is_endobj_delimiter(b))
            {
                self.0 = &bytes[pos + 6..];
                return Ok((&bytes[..end], true));
            }
            scan = pos.saturating_sub(1).max(end + 1);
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

fn read_int_value(mut probe: Tokens<'_>) -> Option<IntValue> {
    let first = number(probe.next().ok()?).ok()?;
    if let Ok(gen_tok) = probe.next()
        && let Ok(generation) = number(gen_tok)
        && matches!(probe.next(), Ok(b"R"))
    {
        return Some(IntValue::Indirect((first, generation)));
    }
    Some(IntValue::Direct(first))
}

fn skip_ws_and_comments(bytes: &[u8], mut pos: usize) -> usize {
    while let Some(&b) = bytes.get(pos) {
        if b == b'%' {
            let skip = bytes[pos..]
                .iter()
                .position(|&c| matches!(c, b'\r' | b'\n'))
                .unwrap_or(bytes.len() - pos);
            pos += skip;
        } else if space(b) {
            pos += 1;
        } else {
            break;
        }
    }
    pos
}

fn is_endobj_delimiter(b: u8) -> bool {
    space(b)
        || matches!(
            b,
            b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
        )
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
fn inflate(bytes: &[u8], cap: usize, left: &mut usize) -> Result<Vec<u8>> {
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
    *left -= decoded.len();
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
fn pdf_endstream_fallback_scan_is_linear_on_repeated_endstream_open_angle_and_paren() {
    use std::time::{Duration, Instant};

    for (pattern, close) in [
        (b"\nendstream<".as_slice(), b">".as_slice()),
        (b"\nendstream(".as_slice(), b")".as_slice()),
        (b"\nendstream <".as_slice(), b">".as_slice()),
        (b"\nendstream (".as_slice(), b")".as_slice()),
    ] {
        let repeats = (2 << 20) / pattern.len();
        let mut pdf = Vec::with_capacity((2 << 20) + 128);
        pdf.extend_from_slice(b"%PDF-1.7\n1 0 obj\n<< /Length 2 0 R >>\nstream\n");
        for _ in 0..repeats {
            pdf.extend_from_slice(pattern);
        }
        pdf.extend_from_slice(close);
        pdf.extend_from_slice(b"\n%%EOF");
        let started = Instant::now();
        let result = extract(&pdf, INPUT_BYTES);
        let elapsed = started.elapsed();
        assert!(matches!(result, Err(Error::Unreadable)));
        assert!(
            elapsed < Duration::from_secs(2),
            "fallback scan took {elapsed:?} for pattern {pattern:?}"
        );
    }

    // Adjacent "\nendstream   \nendstream\nendobj" must find the real closing delimiter.
    let body = b"BT (adjacent ok) Tj ET\nendstream   ";
    let mut pdf = b"%PDF-1.7\n1 0 obj\n<< /Length 2 0 R >>\nstream\n".to_vec();
    pdf.extend_from_slice(body);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");
    pdf.extend(format!("2 0 obj % hide forward hint\n{} endobj\n%%EOF", body.len()).as_bytes());
    let text = extract(&pdf, INPUT_BYTES).expect("adjacent endstream delimiter");
    assert_eq!(text, "adjacent ok");
}
