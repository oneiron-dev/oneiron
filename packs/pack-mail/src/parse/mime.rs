// PORTED FROM crates/oneiron/src/mail_pack/mime.rs @ fc850abbb26
//! An RFC 5322 and MIME reader: one message's header fields, decoded (RFC 2047 encoded words, RFC 2231 parameters,
//! the charsets of `text::decode_charset`), and its part tree. Parts are numbered the way Gmail numbers them: `""`
//! for the message, `"0"`, `"1"` for a multipart's children, `"1.0"` below them, so a message read from an mbox
//! export names its attachments by the part ids the Gmail wire opens them by. The bounds are values handed in.

use core_pack_api::base::hex::nibble_any_case;

use super::address::{address_list, address_places, display_name, AddressPlace};
use super::text::decode_charset_or_fallback as decode_charset;
use super::{base64_bytes, AttachmentPart};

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

/// A header block's fields (names lowercased, values unfolded, at most `max` kept) and where the body starts.
fn split_header(bytes: &[u8], max: usize) -> (Fields, usize) {
    let mut fields: Fields = Vec::new();
    for line in lines(bytes) {
        let text = &bytes[line.start..line.end];
        if text.is_empty() {
            return (fields, line.next);
        }
        if matches!(text[0], b' ' | b'\t') {
            if let Some((_, value)) = fields.last_mut() {
                value.extend_from_slice(text);
            }
            continue;
        }
        let Some(colon) = text.iter().position(|&b| b == b':') else { continue };
        let name = String::from_utf8_lossy(&text[..colon]).trim().to_ascii_lowercase();
        if !name.is_empty() && !name.contains(char::is_whitespace) && fields.len() < max {
            fields.push((name, text[colon + 1..].trim_ascii_start().to_vec()));
        }
    }
    (fields, bytes.len())
}

/// The byte a `=XX` or `%XX` escape at `at` names.
fn hex_pair(bytes: &[u8], at: usize) -> Option<u8> {
    Some((nibble_any_case(*bytes.get(at + 1)?)? << 4) | nibble_any_case(*bytes.get(at + 2)?)?)
}

/// A header value's words: RFC 2047 encoded words decoded, the space between two of them dropped, 8-bit text read
/// as UTF-8 (Windows-1252 when it is not UTF-8).
pub fn decode_words(raw: &[u8]) -> String {
    let text = decode_charset(raw, None);
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    let mut after_word = false;
    while let Some(start) = rest.find("=?") {
        let (before, candidate) = rest.split_at(start);
        if let Some((decoded, used)) = encoded_word(candidate) {
            if !(after_word && before.chars().all(|c| c == ' ' || c == '\t')) {
                out.push_str(before);
            }
            out.push_str(&decoded);
            rest = &candidate[used..];
            after_word = true;
        } else {
            out.push_str(before);
            out.push_str("=?");
            rest = &candidate[2..];
            after_word = false;
        }
    }
    out.push_str(rest);
    out
}

/// One encoded word at the start of `text`: its words, and how many bytes of `text` it took.
fn encoded_word(text: &str) -> Option<(String, usize)> {
    let body = text.strip_prefix("=?")?;
    let (charset, body) = body.split_once('?')?;
    let (encoding, body) = body.split_once('?')?;
    let end = body.find("?=")?;
    let payload = &body[..end];
    if charset.is_empty() || payload.contains(' ') {
        return None;
    }
    let used = 2 + charset.len() + 1 + encoding.len() + 1 + end + 2;
    let bytes = match encoding {
        "B" | "b" => base64_bytes(payload.trim_end_matches('='))?,
        "Q" | "q" => unescape(payload.as_bytes(), b'=', true),
        _ => return None,
    };
    let charset = charset.split('*').next().unwrap_or(charset);
    Some((decode_charset(&bytes, Some(charset)), used))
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
/// name, RFC 2231 continuations joined and their charsets read.
#[derive(Debug, Clone, Default)]
struct Parameterized {
    value: String,
    params: Vec<(String, String)>,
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
            let base = &group[0].0;
            params.retain(|(name, _)| name != base);
            params.push((base.clone(), decode_charset(&bytes, charset)));
        }
        Self { value, params }
    }

    fn param(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|(held, _)| held == name).map(|(_, value)| value.as_str())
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
            .unwrap_or_else(|| Parameterized { value: "text/plain".to_owned(), params: Vec::new() });
        let transfer = field_text(&fields, "content-transfer-encoding").map(|v| v.trim().to_ascii_lowercase()).unwrap_or_default();
        let body = &bytes[body_start.min(bytes.len())..];
        let mut part = Self { part_id, fields, content_type, transfer, body, children: Vec::new() };
        let boundary = part.content_type.param("boundary").filter(|b| !b.is_empty()).map(str::to_owned);
        if let Some(boundary) = boundary.filter(|_| part.is_multipart() && depth < bounds.depth) {
            for (index, child) in split_multipart(body, boundary.as_bytes()).into_iter().enumerate() {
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

/// A multipart body's parts, between its boundary lines. The line break before a boundary line belongs to it.
fn split_multipart<'m>(body: &'m [u8], boundary: &[u8]) -> Vec<&'m [u8]> {
    let mut parts = Vec::new();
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
                if closing {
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
    let mut clean: String = body.iter().filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/')).map(|&b| char::from(b)).collect();
    if clean.len() % 4 == 1 {
        clean.pop();
    }
    base64_bytes(&clean).unwrap_or_default()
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

    /// Its text parts and its attachments, the way the Gmail wire reads a message: a part with a file name, an
    /// attachment disposition, or a type that is not text is an attachment.
    pub fn body(&self) -> MimeBody {
        let mut out = MimeBody::default();
        collect(&self.root, &mut out);
        out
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
        .and_then(|d| d.param("filename"))
        .or_else(|| part.content_type.param("name"))
        .map(|name| decode_words(name.as_bytes()))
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
/// still names each address field it carries, however late.
pub fn raw_address_headers(bytes: &[u8]) -> AddressHeaders {
    let mut fields: [Option<Vec<u8>>; 4] = Default::default();
    let mut continued: Option<usize> = None;
    for line in lines(bytes) {
        let text = &bytes[line.start..line.end];
        if text.is_empty() {
            break;
        }
        if matches!(text[0], b' ' | b'\t') {
            if let Some(value) = continued.and_then(|slot| fields[slot].as_mut()) {
                value.extend_from_slice(text);
            }
            continue;
        }
        continued = None;
        let Some(colon) = text.iter().position(|&b| b == b':') else { continue };
        let name = String::from_utf8_lossy(&text[..colon]).trim().to_ascii_lowercase();
        if let Some(slot) = ADDRESS_FIELDS.iter().position(|field| *field == name)
            && fields[slot].is_none()
        {
            fields[slot] = Some(text[colon + 1..].trim_ascii_start().to_vec());
            continued = Some(slot);
        }
    }
    let [from, reply_to, to, cc] = fields.map(|value| value.as_deref().map(address_values).unwrap_or_default());
    AddressHeaders { from, reply_to, to, cc }
}

/// The mailboxes of one raw address field value, one entry each. The value is split at its top-level commas BEFORE
/// any encoded word is decoded, so a comma an encoded display name decodes to never splits a mailbox.
fn address_values(value: &[u8]) -> Vec<String> {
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
/// `<...>` in order; a value with none is read as ids split at white space.
pub fn message_ids(value: &str) -> Vec<String> {
    let bracketed: Vec<String> = value
        .split('<')
        .skip(1)
        .filter_map(|piece| piece.split_once('>').map(|(id, _)| id.trim().to_owned()))
        .filter(|id| !id.is_empty())
        .collect();
    if bracketed.is_empty() && !value.contains('<') {
        return value.split_whitespace().map(str::to_owned).collect();
    }
    bracketed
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

    #[test]
    fn message_ids_lose_their_brackets_and_keep_their_order() {
        assert_eq!(message_ids("<a@x> <b@y>\r\n <c@z>"), vec!["a@x", "b@y", "c@z"]);
        assert_eq!(message_ids("bare@x"), vec!["bare@x"]);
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
            let word = format!("=?UTF-8?B?{}?=", crate::parse::base64::encode(name.as_bytes(), crate::parse::base64::STANDARD));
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
