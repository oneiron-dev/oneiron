// PORTED FROM crates/oneiron/src/mail_pack/mime.rs @ fc850abbb26
//! An RFC 5322 and MIME reader: one message's header fields, decoded (RFC 2047 encoded words, RFC 2231 parameters,
//! the charsets of `text::decode_charset`), and its part tree. Parts are numbered the way Gmail numbers them: `""`
//! for the message, `"0"`, `"1"` for a multipart's children, `"1.0"` below them, so a message read from an mbox
//! export names its attachments by the part ids the Gmail wire opens them by. The bounds are values handed in.

use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use base64::Engine as _;
use core_pack_api::base::hex::nibble_any_case;

use super::address::{address_list, address_places, display_name, AddressPlace};
use super::text::decode_charset;
use super::AttachmentPart;

/// Base64 as mail writes it: the standard alphabet alone, padding at the end or none, stray trailing bits allowed.
const LENIENT_BASE64: GeneralPurpose =
    GeneralPurpose::new(&base64::alphabet::STANDARD, GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent).with_decode_allow_trailing_bits(true));
/// The most bytes of one address field read ([`raw_address_headers`]); a longer field names no mailbox that reads.
pub const ADDRESS_FIELD_BYTES: usize = 64 * 1024;

/// How far one message is read. The spine reads these from the Setting `mail.parse.bounds`; [`ParseBounds::DEFAULT`]
/// holds the numbers it declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseBounds {
    /// The deepest part nesting read.
    pub depth: usize,
    /// The most parts one message is read into.
    pub parts: usize,
    /// The most header fields one part keeps.
    pub fields: usize,
}

impl ParseBounds {
    pub const DEFAULT: ParseBounds = ParseBounds { depth: 32, parts: 1_024, fields: 1_024 };
}

/// One line of a byte text: where it starts, where its words end (before its `\r\n` or `\n`), where the next starts.
#[derive(Debug, Clone, Copy)]
pub(super) struct Line {
    pub start: usize,
    pub end: usize,
    pub next: usize,
}

pub(super) fn lines(bytes: &[u8]) -> impl Iterator<Item = Line> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        if at >= bytes.len() {
            return None;
        }
        let start = at;
        let (end, next) = match bytes[start..].iter().position(|&b| b == b'\n') {
            Some(offset) => {
                let newline = start + offset;
                (if newline > start && bytes[newline - 1] == b'\r' { newline - 1 } else { newline }, newline + 1)
            }
            None => (bytes.len(), bytes.len()),
        };
        at = next;
        Some(Line { start, end, next })
    })
}

type Fields = Vec<(String, Vec<u8>)>;

/// Reads a header block field by field, to its empty line, and answers where the body starts. For each field,
/// `hold` is asked with its name (lowercased) how many bytes of its value to hold, or `None` to pass it over; a field
/// held is handed to `field` with its folded lines joined to it. The folded lines of a field passed over join no
/// field. The one reader of a header block: the part reader and the address-header reader differ in what they hold.
fn read_header(bytes: &[u8], mut hold: impl FnMut(&str) -> Option<usize>, mut field: impl FnMut(String, Vec<u8>)) -> usize {
    let mut current: Option<(String, Vec<u8>, usize)> = None;
    let mut body = bytes.len();
    for line in lines(bytes) {
        let text = &bytes[line.start..line.end];
        if text.is_empty() {
            body = line.next;
            break;
        }
        if matches!(text[0], b' ' | b'\t') {
            if let Some((_, value, room)) = current.as_mut() {
                value.extend_from_slice(&text[..text.len().min(room.saturating_sub(value.len()))]);
            }
            continue;
        }
        if let Some((name, value, _)) = current.take() {
            field(name, value);
        }
        let Some(colon) = text.iter().position(|&b| b == b':') else { continue };
        let name = String::from_utf8_lossy(&text[..colon]).trim().to_ascii_lowercase();
        if let Some(room) = hold(&name) {
            let value = text[colon + 1..].trim_ascii_start();
            current = Some((name, value[..value.len().min(room)].to_vec(), room));
        }
    }
    if let Some((name, value, _)) = current {
        field(name, value);
    }
    body
}

/// A header block's fields (names lowercased, values unfolded, at most `max` kept) and where the body starts.
fn split_header(bytes: &[u8], max: usize) -> (Fields, usize) {
    let (mut fields, mut held): (Fields, usize) = (Vec::new(), 0);
    let hold = |name: &str| {
        (!name.is_empty() && !name.contains(char::is_whitespace) && held < max).then(|| {
            held += 1;
            usize::MAX
        })
    };
    let body = read_header(bytes, hold, |name, value| fields.push((name, value)));
    (fields, body)
}

/// The byte a `=XX` or `%XX` escape at `at` names.
fn hex_pair(bytes: &[u8], at: usize) -> Option<u8> {
    Some((nibble_any_case(*bytes.get(at + 1)?)? << 4) | nibble_any_case(*bytes.get(at + 2)?)?)
}

/// A header value's words: RFC 2047 encoded words decoded, the space between two of them dropped, 8-bit text read
/// as UTF-8 (Windows-1252 when it is not UTF-8).
pub fn decode_words(raw: &[u8]) -> String {
    decode_words_counted(raw).0
}

/// [`decode_words`], and the bytes its searches passed over: its work. The place where a search for a word's end
/// stopped is kept, and no later start before that place searches again; a base64 payload is decoded only when
/// every byte of it is base64. So the work is linear in the value, however many starts it holds.
fn decode_words_counted(raw: &[u8]) -> (String, usize) {
    let text = decode_charset(raw, None);
    let mut out = String::with_capacity(text.len());
    let (mut at, mut after_word, mut stop, mut steps) = (0_usize, false, None, 0_usize);
    while let Some(found) = text[at..].find("=?") {
        let start = at + found;
        let before = &text[at..start];
        if let Some((decoded, next)) = encoded_word(&text, start, &mut stop, &mut steps) {
            if !(after_word && before.chars().all(|c| c == ' ' || c == '\t')) {
                out.push_str(before);
            }
            out.push_str(&decoded);
            (at, after_word) = (next, true);
        } else {
            out.push_str(before);
            out.push_str("=?");
            (at, after_word) = (start + 2, false);
        }
    }
    out.push_str(&text[at..]);
    (out, steps)
}

/// The encoded word that starts at `start` of `text`: its words, and where the text goes on after it. `stop` is
/// where the last search for a word's end stopped (at the first space or `?=` after a payload's start, or at the
/// end of `text`) and whether a word ends there. A later word's payload never starts before an earlier one's, so a
/// payload that starts at or before that place ends there too and is not searched again.
fn encoded_word(text: &str, start: usize, stop: &mut Option<(usize, bool)>, steps: &mut usize) -> Option<(String, usize)> {
    let bytes = text.as_bytes();
    let header = text[start + 2..].split_once('?').and_then(|(charset, rest)| Some((charset, rest.split_once('?')?.0)));
    let Some((charset, encoding)) = header else {
        *steps += text.len() - start;
        return None;
    };
    let payload_at = start + charset.len() + encoding.len() + 4;
    *steps += payload_at - start;
    if charset.is_empty() {
        return None;
    }
    let (end, ends_a_word) = match *stop {
        Some(known) if payload_at <= known.0 => known,
        _ => {
            let end = (payload_at..bytes.len()).find(|&i| bytes[i] == b' ' || (bytes[i] == b'?' && bytes.get(i + 1) == Some(&b'='))).unwrap_or(bytes.len());
            *steps += end - payload_at;
            *stop.insert((end, bytes.get(end) == Some(&b'?')))
        }
    };
    if !ends_a_word {
        return None;
    }
    let payload = &text[payload_at..end];
    let decoded = match encoding {
        "B" | "b" => {
            // A later start's payload begins after a `?`, which is no base64 and stops this look: no byte is looked
            // at for two starts, and a payload that cannot decode is never handed to the decoder.
            let base64 = payload.bytes().take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=')).count();
            *steps += base64;
            if base64 < payload.len() {
                return None;
            }
            LENIENT_BASE64.decode(payload.trim_end_matches('=')).ok()?
        }
        "Q" | "q" => unescape(payload.as_bytes(), b'=', true),
        _ => return None,
    };
    let charset = charset.split('*').next().unwrap_or(charset);
    Some((decode_charset(&decoded, Some(charset)), end + 2))
}

/// Bytes with each `<escape>XX` read as the byte it names (an escape that names none stays); with `underscore`, an
/// `_` is a space (RFC 2047 "Q"). One reader for "Q", RFC 2231's percent form and a quoted-printable line.
fn unescape(bytes: &[u8], escape: u8, underscore: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == escape
            && let Some(byte) = hex_pair(bytes, at)
        {
            out.push(byte);
            at += 3;
            continue;
        }
        out.push(if underscore && bytes[at] == b'_' { b' ' } else { bytes[at] });
        at += 1;
    }
    out
}

/// The pieces of a parameterized value, split at the `;` outside quotes.
fn split_params(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let (mut quoted, mut escaped) = (false, false);
    for ch in value.chars() {
        if escaped {
            escaped = false;
        } else if ch == '\\' && quoted {
            escaped = true;
        } else if ch == '"' {
            quoted = !quoted;
        } else if ch == ';' && !quoted {
            out.push(std::mem::take(&mut current));
            continue;
        }
        current.push(ch);
    }
    out.push(current);
    out
}

/// A parameter value without its quotes and escapes.
fn unquote(value: &str) -> String {
    let value = value.trim();
    let Some(inner) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) else {
        return value.to_owned();
    };
    let mut out = String::with_capacity(inner.len());
    let mut escaped = false;
    for ch in inner.chars() {
        if escaped || ch != '\\' {
            out.push(ch);
            escaped = false;
        } else {
            escaped = true;
        }
    }
    out
}

/// A `Content-Type` or `Content-Disposition` value: its first word, lowercased, and its parameters by lowercased
/// name, RFC 2231 continuations joined and their charsets read. `extended` names the parameters read from RFC 2231.
#[derive(Debug, Clone, Default)]
struct Parameterized {
    value: String,
    params: Vec<(String, String)>,
    extended: Vec<String>,
}

impl Parameterized {
    fn parse(raw: &str) -> Self {
        let mut pieces = split_params(raw).into_iter();
        let value = pieces.next().unwrap_or_default().trim().to_ascii_lowercase();
        let mut params: Vec<(String, String)> = Vec::new();
        let mut extended: Vec<(String, u32, bool, String)> = Vec::new();
        for piece in pieces {
            let Some((name, value)) = piece.split_once('=') else { continue };
            let (name, value) = (name.trim().to_ascii_lowercase(), unquote(value));
            match name.split_once('*') {
                Some((base, "")) => extended.push((base.to_owned(), 0, true, value)),
                Some((base, rest)) => {
                    let Ok(index) = rest.trim_end_matches('*').parse::<u32>() else { continue };
                    extended.push((base.to_owned(), index, rest.ends_with('*'), value));
                }
                None => params.push((name, value)),
            }
        }
        extended.sort_by(|l, r| (l.0.as_str(), l.1).cmp(&(r.0.as_str(), r.1)));
        // An extended parameter stands for the plain one of its name: those are dropped in one pass, not one pass
        // for each extended name (a hostile field holds thousands of them).
        let named: std::collections::HashSet<&str> = extended.iter().map(|piece| piece.0.as_str()).collect();
        params.retain(|(name, _)| !named.contains(name.as_str()));
        for group in extended.chunk_by(|l, r| l.0 == r.0) {
            let (mut bytes, mut charset) = (Vec::new(), None::<&str>);
            for (index, (_, _, encoded, value)) in group.iter().enumerate() {
                if !*encoded {
                    bytes.extend_from_slice(value.as_bytes());
                    continue;
                }
                let mut text = value.as_str();
                if index == 0
                    && let [set, _language, rest] = text.splitn(3, '\'').collect::<Vec<_>>()[..]
                {
                    charset = Some(set).filter(|s| !s.is_empty());
                    text = rest;
                }
                bytes.extend(unescape(text.as_bytes(), b'%', false));
            }
            params.push((group[0].0.clone(), decode_charset(&bytes, charset)));
        }
        let extended = extended.chunk_by(|l, r| l.0 == r.0).map(|group| group[0].0.clone()).collect();
        Self { value, params, extended }
    }

    fn param(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|(held, _)| held == name).map(|(_, value)| value.as_str())
    }

    /// A parameter as text: an RFC 2231 value as it decodes (RFC 2047 words have no place in it, RFC 2047 5), any
    /// other with its encoded words decoded, as mail clients write a name.
    fn text_param(&self, name: &str) -> Option<String> {
        let value = self.param(name)?;
        Some(if self.extended.iter().any(|held| held == name) { value.to_owned() } else { decode_words(value.as_bytes()) })
    }
}

/// One entity of a message: its header fields and its body, still transfer-encoded, or its children for a multipart.
#[derive(Debug, Clone)]
struct MimePart<'m> {
    part_id: String,
    fields: Fields,
    content_type: Parameterized,
    transfer: String,
    body: &'m [u8],
    children: Vec<MimePart<'m>>,
}

/// The first field named `name` (lowercase), as text.
fn field_text(fields: &[(String, Vec<u8>)], name: &str) -> Option<String> {
    fields.iter().find(|(held, _)| held == name).map(|(_, value)| decode_charset(value, None))
}

impl<'m> MimePart<'m> {
    fn parse(bytes: &'m [u8], part_id: String, depth: usize, budget: &mut usize, bounds: &ParseBounds) -> Self {
        let (fields, body_start) = split_header(bytes, bounds.fields);
        let content_type = field_text(&fields, "content-type")
            .map(|value| Parameterized::parse(&value))
            .filter(|parsed| parsed.value.contains('/'))
            .unwrap_or_else(|| Parameterized { value: "text/plain".to_owned(), params: Vec::new(), extended: Vec::new() });
        let transfer = field_text(&fields, "content-transfer-encoding").map(|v| v.trim().to_ascii_lowercase()).unwrap_or_default();
        let body = &bytes[body_start.min(bytes.len())..];
        let mut part = Self { part_id, fields, content_type, transfer, body, children: Vec::new() };
        let boundary = part.content_type.param("boundary").filter(|b| !b.is_empty()).map(str::to_owned);
        if let Some(boundary) = boundary.filter(|_| part.is_multipart() && depth < bounds.depth) {
            for (index, child) in split_multipart(body, boundary.as_bytes(), *budget).into_iter().enumerate() {
                if *budget == 0 {
                    break;
                }
                *budget -= 1;
                let child_id = if part.part_id.is_empty() { index.to_string() } else { format!("{}.{index}", part.part_id) };
                part.children.push(Self::parse(child, child_id, depth + 1, budget, bounds));
            }
        }
        part
    }

    fn is_multipart(&self) -> bool {
        self.content_type.value.starts_with("multipart/")
    }

    /// The body's bytes, its transfer encoding undone.
    fn decoded(&self) -> Vec<u8> {
        match self.transfer.as_str() {
            "base64" => base64_body(self.body),
            "quoted-printable" => quoted_printable(self.body),
            _ => self.body.to_vec(),
        }
    }
}

/// A multipart body's first `max` parts, between its boundary lines: the body is read no further than the last of
/// them, so siblings past the part budget are never listed. The line break before a boundary line belongs to it.
fn split_multipart<'m>(body: &'m [u8], boundary: &[u8], max: usize) -> Vec<&'m [u8]> {
    let mut parts = Vec::new();
    if max == 0 {
        return parts;
    }
    let mut open: Option<usize> = None;
    let mut content_end = 0;
    for line in lines(body) {
        let text = &body[line.start..line.end];
        if let Some(rest) = text.strip_prefix(b"--").and_then(|rest| rest.strip_prefix(boundary)) {
            let rest = rest.trim_ascii_end();
            let closing = rest == b"--";
            if rest.is_empty() || closing {
                if let Some(start) = open.take() {
                    parts.push(&body[start..content_end.max(start)]);
                }
                if closing || parts.len() == max {
                    return parts;
                }
                open = Some(line.next);
                content_end = line.next;
                continue;
            }
        }
        content_end = line.end;
    }
    if let Some(start) = open {
        parts.push(&body[start..]);
    }
    parts
}

/// A base64 body as mail writes it: line breaks and stray characters skipped, padding or none, a lone last digit
/// dropped. Not base64 at all: no bytes.
fn base64_body(body: &[u8]) -> Vec<u8> {
    let mut clean: Vec<u8> = body.iter().copied().filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/')).collect();
    if clean.len() % 4 == 1 {
        clean.pop();
    }
    LENIENT_BASE64.decode(&clean).unwrap_or_default()
}

fn quoted_printable(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len());
    for line in lines(body) {
        let text = body[line.start..line.end].trim_ascii_end();
        let (text, soft) = text.strip_suffix(b"=").map_or((text, false), |t| (t, true));
        out.extend(unescape(text, b'=', false));
        if !soft {
            out.extend_from_slice(&body[line.end..line.next]);
        }
    }
    out
}

/// One message read whole, within its bounds.
#[derive(Debug, Clone)]
pub struct MimeMessage<'m> {
    root: MimePart<'m>,
}

/// A message's plain-text parts and HTML parts (each decoded to text) and its attachments, described.
#[derive(Debug, Clone, Default)]
pub struct MimeBody {
    pub plain: Vec<String>,
    pub html: Vec<String>,
    pub attachments: Vec<AttachmentPart>,
}

/// The address fields a reply reads, in the order of [`AddressHeaders`]'s fields.
const ADDRESS_FIELDS: [&str; 4] = ["from", "reply-to", "to", "cc"];

/// One message's address headers as its raw source names them, one entry per mailbox (display names decoded).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddressHeaders {
    pub from: Vec<String>,
    pub reply_to: Vec<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
}

impl<'m> MimeMessage<'m> {
    pub fn parse(raw: &'m [u8], bounds: &ParseBounds) -> Self {
        let mut budget = bounds.parts;
        Self { root: MimePart::parse(raw, String::new(), 0, &mut budget, bounds) }
    }

    /// Whether the message has a header field at all.
    pub fn has_fields(&self) -> bool {
        !self.root.fields.is_empty()
    }

    /// The first header field named `name`, its encoded words decoded.
    pub fn header(&self, name: &str) -> Option<String> {
        let name = name.to_ascii_lowercase();
        self.root.fields.iter().find(|(held, _)| *held == name).map(|(_, value)| decode_words(value).trim().to_owned())
    }

    /// The first header field named `name` as it is written: no encoded word is decoded (a `Message-ID` and a
    /// reference are structured text, never encoded words).
    pub fn raw_header(&self, name: &str) -> Option<String> {
        field_text(&self.root.fields, &name.to_ascii_lowercase())
    }

    /// Its text parts and its attachments, the way the Gmail wire reads a message: a part with a file name, an
    /// attachment disposition, or a type that is not text is an attachment.
    pub fn body(&self) -> MimeBody {
        let mut out = MimeBody::default();
        collect(&self.root, &mut out);
        out
    }

    /// The first `text/calendar` part: its `method` in capitals and its bytes as the sender wrote them. (A calendar
    /// part with no file name is neither text nor an attachment of [`Self::body`].)
    pub fn calendar(&self) -> Option<(String, Vec<u8>)> {
        fn find<'p, 'm>(part: &'p MimePart<'m>) -> Option<&'p MimePart<'m>> {
            if part.is_multipart() { part.children.iter().find_map(|child| find(child)) } else { (part.content_type.value == "text/calendar").then_some(part) }
        }
        find(&self.root).map(|part| (part.content_type.param("method").map(|method| method.to_ascii_uppercase()).unwrap_or_default(), part.decoded()))
    }

    /// One part's bytes, by its part id.
    pub fn part_bytes(&self, part_id: &str) -> Option<Vec<u8>> {
        fn find<'p, 'm>(part: &'p MimePart<'m>, id: &str) -> Option<&'p MimePart<'m>> {
            if part.part_id == id { Some(part) } else { part.children.iter().find_map(|child| find(child, id)) }
        }
        find(&self.root, part_id).map(MimePart::decoded)
    }
}

fn collect(part: &MimePart<'_>, out: &mut MimeBody) {
    if part.is_multipart() {
        part.children.iter().for_each(|child| collect(child, out));
        return;
    }
    let disposition = field_text(&part.fields, "content-disposition").map(|value| Parameterized::parse(&value));
    let filename = disposition
        .as_ref()
        .and_then(|d| d.text_param("filename"))
        .or_else(|| part.content_type.text_param("name"))
        .filter(|name| !name.trim().is_empty());
    let attached = disposition.as_ref().is_some_and(|d| d.value == "attachment");
    let media_type = part.content_type.value.as_str();
    if filename.is_some() || attached || !media_type.starts_with("text/") {
        out.attachments.push(AttachmentPart {
            part_id: part.part_id.clone(),
            name: filename.unwrap_or_default(),
            content_type: media_type.to_owned(),
            len: u64::try_from(part.decoded().len()).unwrap_or(u64::MAX),
        });
        return;
    }
    let text = decode_charset(&part.decoded(), part.content_type.param("charset")).replace("\r\n", "\n");
    match media_type {
        "text/plain" => out.plain.push(text),
        "text/html" => out.html.push(text),
        _ => {}
    }
}

/// The address headers of the raw message `bytes`: From, Reply-To, To and Cc, each the first field of its name. The
/// header block is read to its end and only these four are kept, so a message with more fields than a parse keeps
/// still names each address field it carries, however late. A field over [`ADDRESS_FIELD_BYTES`] is not held: it
/// reads as one entry that is no address, so a reply through it is refused, never sent to a cut list.
pub fn raw_address_headers(bytes: &[u8]) -> AddressHeaders {
    let slot = |name: &str| ADDRESS_FIELDS.iter().position(|field| *field == name);
    let mut fields: [Option<Vec<u8>>; 4] = Default::default();
    let mut asked = [false; 4];
    // The first field of each name is held, one byte past the bound at most (so a field over it is known as such).
    let hold = |name: &str| slot(name).filter(|&slot| !std::mem::replace(&mut asked[slot], true)).map(|_| ADDRESS_FIELD_BYTES + 1);
    read_header(bytes, hold, |name, value| {
        if let Some(slot) = slot(&name) {
            fields[slot] = Some(value);
        }
    });
    let [from, reply_to, to, cc] = fields.map(|value| value.as_deref().map(address_values).unwrap_or_default());
    AddressHeaders { from, reply_to, to, cc }
}

/// The mailboxes of one raw address field value, one entry each. The value is split at its top-level commas BEFORE
/// any encoded word is decoded, so a comma an encoded display name decodes to never splits a mailbox.
fn address_values(value: &[u8]) -> Vec<String> {
    if value.len() > ADDRESS_FIELD_BYTES {
        return vec!["(an address field past the bytes read)".to_owned()];
    }
    address_list(&decode_charset(value, None)).iter().map(|mailbox| decoded_mailbox(mailbox)).collect()
}

/// One mailbox (`phrase <address>` or an address): a phrase with encoded words decoded and written as a display name
/// again (a quoted phrase read without its quotes first), the angle address as the sender wrote it. A mailbox with no
/// encoded word, not exactly one top-level angle address ending it, or a `:` in its phrase is left as it is.
fn decoded_mailbox(mailbox: &str) -> String {
    let mailbox = mailbox.trim();
    let (places, unclosed) = address_places(mailbox);
    let mut angles = places.iter().filter(|(_, c, place)| *c == '<' && *place == AddressPlace::Top);
    let (Some(&(open, _, _)), None, false) = (angles.next(), angles.next(), unclosed) else {
        return mailbox.to_owned();
    };
    let (phrase, address) = (mailbox[..open].trim(), &mailbox[open..]);
    if !phrase.contains("=?") || !address.ends_with('>') || phrase.contains(':') {
        return mailbox.to_owned();
    }
    let unquoted = if phrase.len() >= 2 && phrase.starts_with('"') && phrase.ends_with('"') { unquote(phrase) } else { phrase.to_owned() };
    let name = decode_words(unquoted.as_bytes());
    match name.trim() {
        "" => address.to_owned(),
        name => format!("{} {address}", display_name(name)),
    }
}

/// The message ids of a `Message-ID`, `In-Reply-To` or `References` value, without their angle brackets: each
/// `<...>` outside a comment, in order (an angle bracket inside a comment names no id); a value with none is read
/// as ids split at white space, its comments left out.
pub fn message_ids(value: &str) -> Vec<String> {
    let (mut bracketed, mut bare, mut open, mut angled) = (Vec::new(), String::new(), None::<String>, false);
    let (mut comment, mut escaped) = (0_usize, false);
    for character in value.chars() {
        if let Some(id) = open.as_mut() {
            if character == '>' {
                bracketed.extend(open.take().map(|id| id.trim().to_owned()).filter(|id| !id.is_empty()));
            } else {
                id.push(character);
            }
        } else if comment > 0 {
            match character {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '(' => comment += 1,
                ')' => comment -= 1,
                _ => {}
            }
        } else {
            match character {
                '(' => comment = 1,
                '<' => (open, angled) = (Some(String::new()), true),
                other => bare.push(other),
            }
        }
    }
    if angled { bracketed } else { bare.split_whitespace().map(str::to_owned).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn nested(depth: usize) -> Vec<u8> {
        let mut message = b"Content-Type: text/plain\r\n\r\nleaf\r\n".to_vec();
        for level in 0..depth {
            let mut outer = format!("Content-Type: multipart/mixed; boundary=\"b{level}\"\r\n\r\n--b{level}\r\n").into_bytes();
            outer.extend_from_slice(&message);
            outer.extend_from_slice(format!("\r\n--b{level}--\r\n").as_bytes());
            message = outer;
        }
        message
    }

    fn depth_of(part: &MimePart<'_>) -> usize {
        part.children.iter().map(|c| 1 + depth_of(c)).max().unwrap_or(0)
    }

    fn count(part: &MimePart<'_>) -> usize {
        part.children.iter().map(|c| 1 + count(c)).sum()
    }

    #[test]
    fn an_encoded_display_name_with_a_comma_stays_one_mailbox() {
        let raw = b"From: =?UTF-8?Q?Doe=2C_Jane?= <jane@example.org>, bob@example.org\r\nSubject: x\r\n\r\nbody";
        let headers = raw_address_headers(raw);
        assert_eq!(headers.from, vec![r#""Doe, Jane" <jane@example.org>"#.to_owned(), "bob@example.org".to_owned()]);
    }


    #[test]
    fn parts_are_numbered_as_gmail_numbers_them_and_bodies_decode() {
        let raw = b"Content-Type: multipart/mixed; boundary=XX\r\n\r\n--XX\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\ncaf=C3=A9 =\r\nau lait\r\n--XX\r\nContent-Type: application/pdf; name*=utf-8''r%C3%A9sum%C3%A9.pdf\r\nContent-Transfer-Encoding: base64\r\n\r\nJVBE\r\nRg==\r\n--XX--\r\n";
        let message = MimeMessage::parse(raw, &ParseBounds::DEFAULT);
        let body = message.body();
        assert_eq!(body.plain, vec!["café au lait".to_owned()]);
        assert_eq!(body.attachments, vec![AttachmentPart { part_id: "1".into(), name: "résumé.pdf".into(), content_type: "application/pdf".into(), len: 4 }]);
        assert_eq!(message.part_bytes("1").as_deref(), Some(&b"%PDF"[..]));
    }

    /// 200,000 bytes of encoded-word starts, in each shape that made the old search start over (no end at all, an
    /// end behind a space, a far end), are read in work linear in the value; and a long word still reads.
    #[test]
    fn encoded_word_starts_without_number_are_read_in_linear_work() {
        for shape in ["=?a?q?zz", "=?a?q?zz ", "=?a?q?x?=", "=?", "=?a?"] {
            let mut value = shape.repeat(200_000 / shape.len());
            value.push_str("?=");
            let (_, steps) = decode_words_counted(value.as_bytes());
            assert!(steps <= 4 * value.len(), "{shape}: {steps} steps for {} bytes", value.len());
        }
        let long = format!("=?utf-8?q?{}?= =?utf-8?b?w6k=?=", "a".repeat(300));
        assert_eq!(decode_words(long.as_bytes()), format!("{}\u{e9}", "a".repeat(300)));
    }

    /// A word whose end IS found and whose payload does not decode (base64 with a byte that is none, an encoding
    /// that is none) is no word, and the next start is read without searching for that same far end again: 200,000
    /// bytes of such starts, closed once, are read in work linear in the value. A word inside them still reads.
    #[test]
    fn encoded_words_that_end_and_do_not_decode_are_read_in_linear_work() {
        for shape in ["=?a?B?!", "=?a?X?!", "=?a?B?AA"] {
            let mut value = shape.repeat(200_000 / shape.len());
            value.push_str("?=");
            let (read, steps) = decode_words_counted(value.as_bytes());
            assert!(steps <= 4 * value.len(), "{shape}: {steps} steps for {} bytes", value.len());
            assert!(read.starts_with(shape), "{shape}: what is no word stays as written");
        }
        assert_eq!(decode_words(b"=?a?B?!=?utf-8?B?w6k=?= x"), "=?a?B?!\u{e9} x");
    }

    /// An encoded word is base64 in the standard alphabet with its padding at the end, as the old reader held it:
    /// the URL alphabet or padding inside is no word, and the text stays as written.
    #[test]
    fn an_encoded_word_is_strict_base64_in_the_standard_alphabet() {
        assert_eq!(decode_words(b"=?utf-8?B?Pz8/?="), "???");
        assert_eq!(decode_words(b"=?utf-8?B?Pz8_?="), "=?utf-8?B?Pz8_?=");
        assert_eq!(decode_words(b"=?utf-8?B?w6k=w6k=?="), "=?utf-8?B?w6k=w6k=?=");
        assert_eq!(decode_words(b"=?Shift_JIS?B?k/qWew==?="), "\u{65E5}\u{672C}");
    }

    /// The folded line of a field that is not kept (a name that is none, a field past the bound) is not read into
    /// the field before it.
    #[test]
    fn a_fold_of_a_field_not_kept_joins_no_other_field() {
        let message = MimeMessage::parse(b"Subject: a\r\nNo Name: x\r\n folded\r\nX-Late: y\r\n more\r\n\r\n", &ParseBounds { fields: 1, ..ParseBounds::DEFAULT });
        assert_eq!(message.header("subject").as_deref(), Some("a"));
    }

    /// An extended parameter (RFC 2231) stands for the plain one of its name, once, however many a field holds; the
    /// plain parameters of other names stay.
    #[test]
    fn an_extended_parameter_replaces_the_plain_one_of_its_name() {
        let many: String = (0..20_000).map(|n| format!("; p{n}*=utf-8''v{n}")).collect();
        let parsed = Parameterized::parse(&format!("text/plain; name=plain; charset=utf-8; name*0*=utf-8''r%C3%A9; name*1=sum.pdf{many}"));
        assert_eq!(parsed.param("name"), Some("r\u{e9}sum.pdf"));
        assert_eq!(parsed.param("charset"), Some("utf-8"));
        assert_eq!(parsed.param("p19999"), Some("v19999"));
        assert_eq!(parsed.params.len(), 20_002);
    }

    /// Siblings past the part budget are never listed: the body is read no further than the last part kept.
    #[test]
    fn siblings_past_the_part_budget_are_never_listed() {
        let body = "--B\r\n\r\nx\r\n".repeat(10_000);
        assert_eq!(split_multipart(body.as_bytes(), b"B", 3).len(), 3);
        assert!(split_multipart(body.as_bytes(), b"B", 0).is_empty());
    }

    /// An address field over the bytes read is held as one entry that is no address, never as a cut list.
    #[test]
    fn an_address_field_past_its_bytes_names_no_address() {
        let raw = format!("To: {}\r\nFrom: a@example.org\r\n\r\n", "p@example.org, ".repeat(ADDRESS_FIELD_BYTES / 10));
        let headers = raw_address_headers(raw.as_bytes());
        assert_eq!(headers.to.len(), 1);
        assert_eq!(crate::parse::normal_address(&headers.to[0]), None);
        assert_eq!(headers.from, vec!["a@example.org".to_owned()]);
    }

    /// An angle bracket inside a comment names no id: two messages with one comment and two ids keep two ids.
    #[test]
    fn a_message_id_is_read_after_its_comments() {
        assert_eq!(message_ids("(was <old@example.org>) <real@example.org>"), vec!["real@example.org"]);
        assert_eq!(message_ids("(a \\) <x@example.org> (nested)) <b@example.org> (c)"), vec!["b@example.org"]);
        assert_eq!(message_ids("bare@example.org (note)"), vec!["bare@example.org"]);
    }

    #[test]
    fn message_ids_lose_their_brackets_and_keep_their_order() {
        assert_eq!(message_ids("<a@example.org> <b@example.com>\r\n <c@example.net>"), vec!["a@example.org", "b@example.com", "c@example.net"]);
        assert_eq!(message_ids("bare@example.org"), vec!["bare@example.org"]);
        assert!(message_ids("<>").is_empty());
    }

    proptest! {
        /// However deep a message nests, the tree read stops at the depth handed in.
        #[test]
        fn nesting_stops_at_the_depth_handed_in(depth in 0usize..48, bound in 1usize..40) {
            let raw = nested(depth);
            let bounds = ParseBounds { depth: bound, ..ParseBounds::DEFAULT };
            let message = MimeMessage::parse(&raw, &bounds);
            prop_assert_eq!(depth_of(&message.root), depth.min(bound));
        }

        /// However many parts a message holds, no more than the part bound are read.
        #[test]
        fn parts_stop_at_the_count_handed_in(parts in 0usize..200, bound in 0usize..150) {
            let mut raw = b"Content-Type: multipart/mixed; boundary=B\r\n\r\n".to_vec();
            (0..parts).for_each(|n| raw.extend_from_slice(format!("--B\r\n\r\npart {n}\r\n").as_bytes()));
            raw.extend_from_slice(b"--B--\r\n");
            let message = MimeMessage::parse(&raw, &ParseBounds { parts: bound, ..ParseBounds::DEFAULT });
            prop_assert_eq!(count(&message.root), parts.min(bound));
        }

        /// However many fields come before it, past the field bound or not, an address field is read.
        #[test]
        fn an_address_field_after_the_field_bound_is_still_read(fillers in 0usize..2_100) {
            let mut raw = String::new();
            (0..fillers).for_each(|n| raw.push_str(&format!("X-Filler-{n}: v\r\n")));
            raw.push_str("Reply-To: late@example.org\r\n\r\nbody");
            prop_assert_eq!(raw_address_headers(raw.as_bytes()).reply_to, vec!["late@example.org".to_owned()]);
        }

        /// A display name of any characters, sent as an encoded word, reads as one mailbox whose address is the one
        /// after it: a comma, colon or bracket the name decodes to never splits the list or names another address.
        #[test]
        fn an_encoded_display_name_never_splits_its_mailbox(name in "\\PC{1,40}") {
            let word = format!("=?UTF-8?B?{}?=", base64::engine::general_purpose::STANDARD.encode(name.as_bytes()));
            let raw = format!("From: {word} <real@example.org>, other@example.org\r\n\r\nbody");
            let from = raw_address_headers(raw.as_bytes()).from;
            prop_assert_eq!(from.len(), 2, "{:?}", from);
            let first = crate::parse::normal_address(&from[0]);
            prop_assert_eq!(first.as_deref(), Some("real@example.org"));
        }

        /// Any bytes at all read without a panic, and a part id named by the tree opens.
        #[test]
        fn any_bytes_read_without_a_panic(raw in proptest::collection::vec(any::<u8>(), 0..512)) {
            let message = MimeMessage::parse(&raw, &ParseBounds::DEFAULT);
            let body = message.body();
            for attachment in &body.attachments {
                prop_assert!(message.part_bytes(&attachment.part_id).is_some());
            }
            let _ = raw_address_headers(&raw);
        }
    }
}
