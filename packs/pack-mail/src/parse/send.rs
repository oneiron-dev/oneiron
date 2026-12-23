// PORTED FROM crates/oneiron/src/mail_pack/reply_mime.rs @ fc850abbb26
//! The RFC 5322 bytes of one send, rendered from one draft revision, the account's address, the act's id and the
//! moment, all handed in. The body is UTF-8 in base64 (the body writer of the old
//! `crates/oneiron/src/channel_identity_provider/mail_html.rs`, text part), so no line of the text reaches the header
//! block or passes the line limit; a subject too long for one line goes in encoded words. A header value with a
//! control character, a subject or a body past a bound that is set, a header line past 998 bytes, an address that is
//! not one bare addr-spec, a send with no To or with an address named twice is refused, never cut. The same draft
//! renders to the same bytes every time: one draft, one envelope.

use std::collections::HashSet;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::RecipientRole;

use super::address::{addr_spec, normal_address};
use super::date::date_text;
use super::DraftToRender;
use crate::forms::{AttachedFile, CalendarPart};

/// The purpose of the id a send's Message-ID is drawn from (to be declared among the pack's purposes).
pub const MESSAGE_ID: Purpose = Purpose::new("mail.message_id");
/// The purpose of the id the boundary between a send's text and its HTML alternative is drawn from.
pub const BODY_BOUNDARY: Purpose = Purpose::new("mail.body_boundary");
/// How large one send may be. The spine reads these from the Setting `mail.send.bounds`; [`SendBounds::DEFAULT`] is
/// what holds while nobody has set it: no bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SendBounds {
    /// The longest Subject, in bytes.
    pub subject: usize,
    /// The longest body, in bytes.
    pub body: usize,
    /// The most references: the oldest go first beyond it.
    pub references: usize,
}

impl SendBounds {
    pub const DEFAULT: SendBounds = SendBounds {
        subject: usize::MAX,
        body: usize::MAX,
        references: usize::MAX,
    };
}
/// The ceilings of the parts of one draft (its calendar part and its attachments). Constants: the bytes travel
/// inline, in the draft revision's record and in the one send request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartBounds {
    /// The most attachments.
    pub attachments: usize,
    /// The most bytes of one part.
    pub part: usize,
    /// The most bytes of all parts together.
    pub parts: usize,
    /// The most bytes of a file name, and of a media type.
    pub file_name: usize,
    pub media_type: usize,
}

impl PartBounds {
    pub const DEFAULT: PartBounds = PartBounds { attachments: 8, part: 1024 * 1024, parts: 2 * 1024 * 1024, file_name: 255, media_type: 255 };
}

/// Why the parts of a draft are refused: one case for each word of the pack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartRefusal {
    TooManyAttachments,
    PartTooLarge,
    PartsTooLarge,
    BadFileName,
    BadMediaType,
    BadCalendarText,
}

impl PartRefusal {
    pub fn why(self) -> &'static str {
        match self {
            PartRefusal::TooManyAttachments => "the draft names more attachments than one draft carries",
            PartRefusal::PartTooLarge => "one part is larger than one part may be",
            PartRefusal::PartsTooLarge => "the parts are together larger than one draft carries",
            PartRefusal::BadFileName => "a file name is empty, only dots or spaces, too long, or holds a control character, a character that turns the writing direction or a path separator",
            PartRefusal::BadMediaType => "a media type is not type/subtype in ASCII and nothing more, or is a multipart or a message type",
            PartRefusal::BadCalendarText => "the calendar text is empty or not UTF-8",
        }
    }
}

/// The rules of a draft's parts, the ceilings first. A file name holds no control character (so no line break),
/// no character that turns the writing direction (a name must not show another ending than it has), no path
/// separator, and is more than dots and spaces; a media type is two RFC 6838 names around one `/`, no parameter,
/// and neither `multipart` nor `message` (RFC 2046 5.2.1 and 5.1: neither is sent in base64); the calendar text
/// is UTF-8, as its part says.
pub fn check_parts(calendar: Option<&CalendarPart>, files: &[AttachedFile], bounds: &PartBounds) -> Result<(), PartRefusal> {
    if files.len() > bounds.attachments {
        return Err(PartRefusal::TooManyAttachments);
    }
    let sizes = || calendar.map(|c| c.text.len()).into_iter().chain(files.iter().map(|f| f.bytes.len()));
    if sizes().any(|size| size > bounds.part) {
        return Err(PartRefusal::PartTooLarge);
    }
    if sizes().sum::<usize>() > bounds.parts {
        return Err(PartRefusal::PartsTooLarge);
    }
    if calendar.is_some_and(|c| c.text.is_empty() || std::str::from_utf8(&c.text).is_err()) {
        return Err(PartRefusal::BadCalendarText);
    }
    // U+200E, U+200F, U+202A to U+202E, U+2066 to U+2069: the marks, embeddings, overrides and isolates of direction.
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let name_ok = |name: &str| name.len() <= bounds.file_name && name.chars().any(|c| c != '.' && c != ' ') && !name.chars().any(|c| c.is_control() || turns(c) || c == '/' || c == '\\');
    let token = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&b));
    let type_ok = |kind: &str| kind.len() <= bounds.media_type && kind.split_once('/').is_some_and(|(top, sub)| token(top) && token(sub) && !top.eq_ignore_ascii_case("multipart") && !top.eq_ignore_ascii_case("message"));
    for file in files {
        if !name_ok(&file.name) {
            return Err(PartRefusal::BadFileName);
        }
        if !type_ok(&file.media_type) {
            return Err(PartRefusal::BadMediaType);
        }
    }
    Ok(())
}

/// The characters one base64 body line holds (RFC 2045 6.8).
const LINE_CHARS: usize = 76;
/// The bytes one header line or one message id holds (RFC 5322 2.1.1), its line break apart.
const LINE_BYTES: usize = 998;

/// The Message-ID of the send of act `act` from the account `from`, without angle brackets: a fingerprint of the act
/// under [`MESSAGE_ID`], written in the Message-ID's own form (`<32 hex>.oneiron@<the account's domain>`). `None`:
/// `from` is no address. Two drafts of one act share it: [`message_id_for_revision`] tells them apart.
pub fn message_id_for(act: &[u8], from: &str) -> Option<String> {
    message_id_of(&[act], from)
}

/// The Message-ID of the send of one draft revision of act `act`: as [`message_id_for`], drawn from the act and the
/// revision together, so two drafts of one act never carry one Message-ID and one revision always carries its own.
pub fn message_id_for_revision(act: &[u8], revision: &[u8], from: &str) -> Option<String> {
    message_id_of(&[act, revision], from)
}

fn message_id_of(parts: &[&[u8]], from: &str) -> Option<String> {
    let from = normal_address(from)?;
    let (_, domain) = from.rsplit_once('@')?;
    Some(format!("{}.oneiron@{domain}", digest_128(MESSAGE_ID, parts)))
}

/// The first 128 bits of the fingerprint of `parts` under `purpose`, as 32 hex digits: the width the old engine
/// wrote into a Message-ID and a boundary.
fn digest_128(purpose: Purpose, parts: &[&[u8]]) -> String {
    hex::encode(&Id::of(purpose, parts).as_bytes()[..16])
}

/// Header text carries no line break or other control character (that is how a value would smuggle a second header
/// into the block) and is no longer than `max`.
fn header_text(value: &str, max: usize) -> Result<(), &'static str> {
    if value.len() > max {
        return Err("a header is too long");
    }
    if value.chars().any(char::is_control) {
        return Err("a header carries a control character");
    }
    Ok(())
}

/// Writes one header field. Refused when a line of it, its name and its continuation's space counted, passes 998
/// bytes.
fn push_header(out: &mut String, name: &str, value: &str) -> Result<(), &'static str> {
    let field = format!("{name}: {value}");
    if field.split("\r\n").any(|line| line.len() > LINE_BYTES) {
        return Err("a header line passes 998 bytes");
    }
    out.push_str(&field);
    out.push_str("\r\n");
    Ok(())
}

/// RFC 2047 `B` encoded words for a subject that is not ASCII, that would read as an encoded word (it holds `=?`) or
/// that is too long for the one line of its field; any other passes as it is. No word passes 75 bytes.
fn encode_word(text: &str) -> String {
    if text.is_ascii() && !text.contains("=?") && text.len() <= LINE_BYTES - "Subject: ".len() {
        return text.to_owned();
    }
    encoded_words(text)
}

/// `text` as RFC 2047 `B` words, whatever it holds.
fn encoded_words(text: &str) -> String {
    let mut words = Vec::new();
    let mut chunk = String::new();
    for character in text.chars() {
        if chunk.len() + character.len_utf8() > 45 {
            words.push(std::mem::take(&mut chunk));
        }
        chunk.push(character);
    }
    words.push(chunk);
    words.iter().map(|word| format!("=?UTF-8?B?{}?=", STANDARD.encode(word))).collect::<Vec<_>>().join("\r\n ")
}

/// A message id in its one form (old `oneiron-store/src/write_envelope/thread_claim/mod.rs`, `canonical_message_id`):
/// the white space around it and one pair of angle brackets dropped; not empty, at most 998 bytes, no control
/// character, no white space, no angle bracket inside.
fn canonical_message_id(id: &str) -> Result<&str, &'static str> {
    let trimmed = id.trim_matches(|c: char| c.is_ascii_whitespace());
    let id = trimmed.strip_prefix('<').and_then(|rest| rest.strip_suffix('>')).unwrap_or(trimmed);
    let ok = !id.is_empty() && id.len() <= LINE_BYTES && !id.chars().any(|c| c.is_control() || c.is_whitespace() || c == '<' || c == '>');
    ok.then_some(id).ok_or("a message id is malformed")
}

/// The RFC 5322 bytes of one send, with an HTML alternative beside the text when `html` is given: `html` is the
/// canonical document [`super::html::sanitize_mail_html`] wrote, sent as it is. `Bcc` is written for a service that
/// reads its envelope from the bytes and drops the header (Gmail does). A reply's `References` are the draft's, each
/// in its one form and once, the answered message last and once, the newest `bounds.references` kept; a malformed one
/// refuses the send.
pub fn render_with(draft: &DraftToRender<'_>, html: Option<&str>, bounds: &SendBounds) -> Result<Vec<u8>, &'static str> {
    render_parts(draft, html, None, &[], bounds)
}

/// [`render_with`], with the draft's parts. The calendar part is the LAST alternative beside the text (and the
/// HTML), `text/calendar; method=...; charset=UTF-8`, its bytes as handed in (base64 carries them unchanged, in
/// lines the wire takes). Files follow the body under `multipart/mixed`, each with its type, its name and an
/// attachment disposition. The parts are checked again here ([`check_parts`]), so no entry renders an unsafe name.
pub fn render_parts(draft: &DraftToRender<'_>, html: Option<&str>, calendar: Option<&CalendarPart>, files: &[AttachedFile], bounds: &SendBounds) -> Result<Vec<u8>, &'static str> {
    check_parts(calendar, files, &PartBounds::DEFAULT).map_err(PartRefusal::why)?;
    let DraftToRender { from, recipients, subject, text, message_id, in_reply_to, references, at } = *draft;
    let from = addr_spec(from).ok_or("the sender is no address")?;
    header_text(subject, bounds.subject)?;
    if text.len() > bounds.body {
        return Err("the body is too long");
    }
    let mut out = String::new();
    push_header(&mut out, "From", &from)?;
    let mut named = HashSet::new();
    for (role, name) in [(RecipientRole::To, "To"), (RecipientRole::Cc, "Cc"), (RecipientRole::Bcc, "Bcc")] {
        let addresses = recipients
            .iter()
            .filter(|r| r.role == role)
            .map(|r| addr_spec(&r.address).ok_or("a recipient is not one address"))
            .collect::<Result<Vec<_>, _>>()?;
        if role == RecipientRole::To && addresses.is_empty() {
            return Err("the send names no To recipient");
        }
        if !addresses.iter().all(|address| named.insert(address.clone())) {
            return Err("a recipient is named twice");
        }
        if !addresses.is_empty() {
            push_header(&mut out, name, &addresses.join(",\r\n "))?;
        }
    }
    push_header(&mut out, "Subject", &encode_word(subject))?;
    push_header(&mut out, "Date", &date_text(at).ok_or("the moment is past the dates mail writes")?)?;
    push_header(&mut out, "Message-ID", &format!("<{}>", canonical_message_id(message_id)?))?;
    let answered = in_reply_to.map(canonical_message_id).transpose()?;
    if let Some(answered) = answered {
        push_header(&mut out, "In-Reply-To", &format!("<{answered}>"))?;
    }
    let mut seen: HashSet<&str> = answered.into_iter().collect();
    let mut chain = Vec::with_capacity(references.len() + 1);
    for reference in references {
        let reference = canonical_message_id(reference)?;
        if seen.insert(reference) {
            chain.push(reference);
        }
    }
    chain.extend(answered);
    let newest = &chain[chain.len().saturating_sub(bounds.references)..];
    if !newest.is_empty() {
        push_header(&mut out, "References", &newest.iter().map(|r| format!("<{r}>")).collect::<Vec<_>>().join("\r\n "))?;
    }
    push_header(&mut out, "MIME-Version", "1.0")?;
    let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    // Text first, HTML second, the calendar last (RFC 2046 5.1.4: the richest form last).
    let method = calendar.map(|c| format!("text/calendar; method={}", c.method.wire()));
    let mut alternatives = vec![("text/plain", text.as_bytes())];
    alternatives.extend(html.map(|html| ("text/html", html.as_bytes())));
    alternatives.extend(calendar.zip(method.as_deref()).map(|(c, kind)| (kind, c.text.as_slice())));
    let bodies: Vec<&[u8]> = alternatives.iter().map(|(_, bytes)| *bytes).collect();
    // Every boundary is drawn from the parts it stands between and holds `_`, which base64 never writes, so no
    // line of a part reads as a boundary; the outer one is no beginning of the inner one.
    let mixed = (!files.is_empty()).then(|| {
        let named: Vec<&[u8]> = bodies.iter().copied().chain(files.iter().flat_map(|f| [f.name.as_bytes(), f.bytes.as_slice()])).collect();
        format!("=_oneiron_mixed_{}", digest_128(BODY_BOUNDARY, &named))
    });
    if let Some(mixed) = &mixed {
        out.push_str(&format!("Content-Type: multipart/mixed; boundary=\"{mixed}\"\r\n\r\n--{mixed}\r\n"));
    }
    if let [(kind, bytes)] = alternatives[..] {
        push_part(&mut out, kind, bytes);
    } else {
        let boundary = format!("=_oneiron_{}", digest_128(BODY_BOUNDARY, &bodies));
        out.push_str(&format!("Content-Type: multipart/alternative; boundary=\"{boundary}\"\r\n\r\n"));
        for (kind, bytes) in &alternatives {
            out.push_str(&format!("--{boundary}\r\n"));
            push_part(&mut out, kind, bytes);
        }
        out.push_str(&format!("--{boundary}--\r\n"));
    }
    if let Some(mixed) = &mixed {
        for file in files {
            // A plain ASCII name stands as it is. Any other is written as the standard's extended parameter
            // (RFC 2231: `filename*=UTF-8''...`, percent-encoded) on a line of its own, with a plain ASCII
            // `filename=` beside it for a reader that knows no extended form; never as encoded words in quotes.
            let plain = file.name.is_ascii() && !file.name.contains('"') && !file.name.contains("=?");
            let ascii: String = file.name.chars().map(|c| if c.is_ascii() && c != '"' && c != '?' { c } else { '_' }).collect();
            let extended = |parameter: &str| if plain { String::new() } else { format!(";\r\n {parameter}*=UTF-8''{}", percent_encoded(&file.name)) };
            out.push_str(&format!("--{mixed}\r\n"));
            push_header(&mut out, "Content-Type", &format!("{}; name=\"{ascii}\"{}", file.media_type, extended("name")))?;
            push_header(&mut out, "Content-Disposition", &format!("attachment; filename=\"{ascii}\"{}", extended("filename")))?;
            out.push_str("Content-Transfer-Encoding: base64\r\n\r\n");
            push_base64(&mut out, &file.bytes);
        }
        out.push_str(&format!("--{mixed}--\r\n"));
    }
    Ok(out.into_bytes())
}

/// `text` as the value of an extended parameter (RFC 2231 with RFC 5987's characters): every byte that is no
/// letter, digit or one of ``!#$&+-.^_`|~`` is written as `%` and two hex digits.
fn percent_encoded(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Writes one body part: its type, then its bytes as UTF-8 in base64, [`LINE_CHARS`] characters a line, so no line
/// of it reaches the header block or passes the line limit.
fn push_part(out: &mut String, kind: &str, bytes: &[u8]) {
    out.push_str(&format!("Content-Type: {kind}; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n"));
    push_base64(out, bytes);
}

/// Bytes in base64, [`LINE_CHARS`] characters a line.
fn push_base64(out: &mut String, bytes: &[u8]) {
    for line in STANDARD.encode(bytes).as_bytes().chunks(LINE_CHARS) {
        out.push_str(std::str::from_utf8(line).unwrap_or_default());
        out.push_str("\r\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{ParseBounds, parse_message_within};
    use core_pack_api::rows::scope::Moment;
    use core_pack_api::Recipient;
    use proptest::prelude::*;

    const AT: Moment = Moment(1_796_000_000_000);

    /// A draft with no part and no HTML, rendered.
    fn render(
        draft: &DraftToRender<'_>,
        bounds: &SendBounds,
    ) -> Result<Vec<u8>, &'static str> {
        render_parts(draft, None, None, &[], bounds)
    }

    fn to(addresses: &[&str]) -> Vec<Recipient> {
        addresses.iter().map(|a| Recipient { role: RecipientRole::To, address: (*a).to_owned() }).collect()
    }

    fn draft<'a>(recipients: &'a [Recipient], message_id: &'a str, in_reply_to: Option<&'a str>, references: &'a [String]) -> DraftToRender<'a> {
        DraftToRender { from: "me@example.org", recipients, subject: "s", text: "t", message_id, in_reply_to, references, at: AT }
    }

    #[test]
    fn one_act_gives_one_message_id_and_two_acts_two() {
        let one = message_id_for(b"act-1", "Me <me@example.org>").unwrap();
        assert_eq!(Some(one.clone()), message_id_for(b"act-1", "me@example.org"));
        assert_ne!(Some(one.clone()), message_id_for(b"act-2", "me@example.org"));
        assert!(one.ends_with(".oneiron@example.org"));
        assert_eq!(one.len(), 32 + ".oneiron@example.org".len());
    }

    /// Two drafts of one act never carry one Message-ID; one revision always carries its own.
    #[test]
    fn two_drafts_of_one_act_give_two_message_ids() {
        let first = message_id_for_revision(b"act-1", b"revision-1", "me@example.org").unwrap();
        assert_eq!(Some(first.clone()), message_id_for_revision(b"act-1", b"revision-1", "me@example.org"));
        assert_ne!(Some(first.clone()), message_id_for_revision(b"act-1", b"revision-2", "me@example.org"));
        assert_ne!(Some(first), message_id_for(b"act-1", "me@example.org"));
    }

    #[test]
    fn references_end_with_the_answered_message_once_and_keep_the_newest() {
        let parents: Vec<String> = (0..60).map(|n| format!("r{n}@example.org")).chain(["p@example.org".to_owned(), "r59@example.org".to_owned()]).collect();
        let bob = to(&["bob@example.org"]);
        let bounds = SendBounds {
            references: 50,
            ..SendBounds::DEFAULT
        };
        let answer = draft(&bob, "m1@example.org", Some("<p@example.org>"), &parents);
        let bytes = render(&answer, &bounds).unwrap();
        let got = parse_message_within(&bytes, &ParseBounds::DEFAULT).unwrap().references;
        assert_eq!(got.len(), bounds.references);
        assert_eq!(got.last().map(String::as_str), Some("p@example.org"));
        assert_eq!(got.first().map(String::as_str), Some("r11@example.org"));
    }

    /// What a send goes to is one address: a group, a comment, a list or a display name in its place is refused.
    #[test]
    fn a_group_a_comment_or_a_list_is_never_sent_to() {
        for address in ["Friends:alice@example.org;", "Friends: <alice@example.org>;", "alice@example.org (note)", "alice@example.org,bob@example.org", "a*@example.org"] {
            assert!(render(&draft(&to(&[address]), "m1@example.org", None, &[]), &SendBounds::DEFAULT).is_err(), "{address}");
        }
    }

    /// A send names a To, and names each address once, whatever its role and its spelling.
    #[test]
    fn a_send_needs_a_to_and_names_each_address_once() {
        let cc_only = [Recipient { role: RecipientRole::Cc, address: "bob@example.org".to_owned() }];
        assert_eq!(render(&draft(&cc_only, "m1@example.org", None, &[]), &SendBounds::DEFAULT), Err("the send names no To recipient"));
        let mut twice = to(&["bob@example.org"]);
        twice.push(Recipient { role: RecipientRole::Bcc, address: "BOB@example.org".to_owned() });
        assert_eq!(render(&draft(&twice, "m1@example.org", None, &[]), &SendBounds::DEFAULT), Err("a recipient is named twice"));
    }

    /// A reply's references are written each once in their one form, the answered message last and once; with none,
    /// no header is written; a malformed one, or a line past 998 bytes, refuses the send.
    #[test]
    fn a_replys_references_are_canonical_and_end_with_the_answered_message() {
        let bob = to(&["bob@example.org"]);
        let references = ["<a@example.org>".to_owned(), "p@example.org".to_owned(), " a@example.org ".to_owned(), "b@example.org".to_owned()];
        let bytes = render(&draft(&bob, "m1@example.org", Some("<p@example.org>"), &references), &SendBounds::DEFAULT).unwrap();
        let back = parse_message_within(&bytes, &ParseBounds::DEFAULT).unwrap();
        assert_eq!(back.references, vec!["a@example.org", "b@example.org", "p@example.org"]);
        assert_eq!(back.in_reply_to, vec!["p@example.org"]);
        let bare = String::from_utf8(render(&draft(&bob, "m1@example.org", None, &[]), &SendBounds { references: 0, ..SendBounds::DEFAULT }).unwrap()).unwrap();
        assert!(!bare.contains("References"));
        assert!(render(&draft(&bob, "m1@example.org", Some("p@example.org"), &["two ids".to_owned()]), &SendBounds::DEFAULT).is_err());
        let long = format!("{}@example.org", "m".repeat(978));
        assert_eq!(render(&draft(&bob, &long, None, &[]), &SendBounds::DEFAULT), Err("a header line passes 998 bytes"));
    }

    /// With no bound set a send is as long as it was written: a subject past what one header line holds reads back
    /// whole, and so does the body. A bound that is set refuses.
    #[test]
    fn a_subject_and_a_body_of_any_length_are_sent_whole_until_a_bound_is_set() {
        let (bob, subject, text) = (
            to(&["bob@example.org"]),
            format!("{}counted", "herons ".repeat(200)),
            "a line of the body\n".repeat(6_000),
        );
        let long = DraftToRender {
            subject: &subject,
            text: &text,
            ..draft(&bob, "m1@example.org", None, &[])
        };
        let bytes = render(&long, &SendBounds::DEFAULT).unwrap();
        let back = parse_message_within(&bytes, &ParseBounds::DEFAULT).unwrap();
        assert!(
            back.subject == subject && back.text == text,
            "{} and {} bytes read back",
            back.subject.len(),
            back.text.len()
        );
        assert_eq!(
            render(
                &long,
                &SendBounds {
                    subject: 900,
                    ..SendBounds::DEFAULT
                }
            ),
            Err("a header is too long")
        );
        assert_eq!(
            render(
                &long,
                &SendBounds {
                    body: 64 * 1024,
                    ..SendBounds::DEFAULT
                }
            ),
            Err("the body is too long")
        );
    }

    /// ASCII text that would read as an encoded word is written as one, so it reads back as the text it is.
    #[test]
    fn a_subject_that_looks_like_an_encoded_word_is_written_as_one() {
        assert_eq!(encode_word("plain words"), "plain words");
        assert_eq!(encode_word("=?utf-8?q?x?="), "=?UTF-8?B?PT91dGYtOD9xP3g/PQ==?=");
    }

    /// A send with an HTML alternative carries the text first and the canonical HTML second, and each reads back.
    #[test]
    fn an_html_alternative_is_sent_beside_its_text() {
        let bob = to(&["bob@example.org"]);
        let html = crate::parse::sanitize_mail_html("<p>Hello <b>Bob</b></p>", &crate::parse::HtmlBounds::DEFAULT).unwrap();
        let bytes = render_with(&draft(&bob, "m1@example.org", None, &[]), Some(&html), &SendBounds::DEFAULT).unwrap();
        assert_eq!(bytes, render_with(&draft(&bob, "m1@example.org", None, &[]), Some(&html), &SendBounds::DEFAULT).unwrap());
        let body = crate::parse::MimeMessage::parse(&bytes, &crate::parse::ParseBounds::DEFAULT).body();
        assert_eq!((body.plain, body.html), (vec!["t".to_owned()], vec![html]));
        assert!(crate::parse::draft_bytes_with_html(&draft(&bob, "m1@example.org", None, &[]), "<script>x()</script>", &SendBounds::DEFAULT, &crate::parse::HtmlBounds::DEFAULT).is_err());
    }

    fn file(name: &str, kind: &str, bytes: &[u8]) -> AttachedFile {
        AttachedFile { name: name.into(), media_type: kind.into(), bytes: bytes.to_vec(), written_from: Vec::new() }
    }

    fn read(bytes: &[u8]) -> (crate::parse::MimeBody, Option<(String, Vec<u8>)>, Vec<AttachedFile>) {
        let message = crate::parse::MimeMessage::parse(bytes, &crate::parse::ParseBounds::DEFAULT);
        let body = message.body();
        let files = body.attachments.iter().map(|a| AttachedFile { name: a.name.clone(), media_type: a.content_type.clone(), bytes: message.part_bytes(&a.part_id).unwrap(), written_from: Vec::new() }).collect();
        (body, message.calendar(), files)
    }

    /// A draft with no part renders to the bytes it rendered to before a draft could carry parts: the length and
    /// the hash of a text render and of a text and HTML render, recorded once from the renderer at df54e13a.
    #[test]
    fn a_draft_with_no_part_renders_the_bytes_recorded_before_parts() {
        let bob = to(&["bob@example.org"]);
        let d = draft(&bob, "m1@example.org", None, &[]);
        let digest = |bytes: Vec<u8>| (bytes.len(), core_pack_api::base::hex::encode(&core_pack_api::rows::store::BlobHash::of(&bytes).0));
        let text = "b8babef14ec55600f14e43041414c70d1d9529d2d8465d9c80438715793b2caf";
        let both = "fa3a460e078bffbd6dbb43ab53a29da76c8df0eebc0c95321834decbaec12da1";
        assert_eq!(digest(render_parts(&d, None, None, &[], &SendBounds::DEFAULT).unwrap()), (227, text.to_owned()));
        assert_eq!(digest(render_with(&d, Some("<p>t</p>"), &SendBounds::DEFAULT).unwrap()), (552, both.to_owned()));
        assert_eq!(digest(render_parts(&d, Some("<p>t</p>"), None, &[], &SendBounds::DEFAULT).unwrap()), (552, both.to_owned()));
    }

    /// A calendar part is the last alternative beside the text and the HTML, with its method, and reads back byte
    /// for byte: no line end of it is rewritten.
    #[test]
    fn a_calendar_part_is_an_alternative_with_its_method_and_its_exact_bytes() {
        use crate::forms::CalendarMethod;
        let bob = to(&["bob@example.org"]);
        let d = draft(&bob, "m1@example.org", None, &[]);
        for (method, name) in [(CalendarMethod::Request, "REQUEST"), (CalendarMethod::Cancel, "CANCEL"), (CalendarMethod::Reply, "REPLY")] {
            let calendar = CalendarPart { method, text: b"BEGIN:VCALENDAR\r\nSUMMARY:caf\xc3\xa9\nEND:VCALENDAR".to_vec(), written_from: Vec::new() };
            let bytes = render_parts(&d, Some("<p>t</p>"), Some(&calendar), &[], &SendBounds::DEFAULT).unwrap();
            assert!(String::from_utf8_lossy(&bytes).contains(&format!("Content-Type: text/calendar; method={name}; charset=UTF-8\r\n")));
            let (body, read_calendar, files) = read(&bytes);
            assert_eq!((body.plain, body.html, files), (vec!["t".to_owned()], vec!["<p>t</p>".to_owned()], Vec::new()));
            assert_eq!(read_calendar, Some((name.to_owned(), calendar.text.clone())));
        }
    }

    /// Files follow the body under `multipart/mixed`; each reads back with its name (plain, not ASCII, long, with a
    /// quote, shaped like an encoded word), its type and its bytes, beside the text and the calendar part.
    #[test]
    fn files_are_sent_under_multipart_mixed_with_their_names_types_and_bytes() {
        let bob = to(&["bob@example.org"]);
        let d = draft(&bob, "m1@example.org", None, &[]);
        let long = "\u{e9}".repeat(120);
        let files = [file("map.pdf", "application/pdf", b"%PDF \x00\xff"), file("r\u{e9}sum\u{e9} \"final\".txt", "text/plain", b"one\ntwo\n"), file(&long, "application/vnd.example+json", b"{}"), file("=?utf-8?q?x?=", "image/png", b"")];
        let calendar = CalendarPart { method: crate::forms::CalendarMethod::Request, text: b"BEGIN:VCALENDAR".to_vec(), written_from: Vec::new() };
        let bytes = render_parts(&d, None, Some(&calendar), &files, &SendBounds::DEFAULT).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("Content-Type: multipart/mixed; boundary="));
        // A name that is not plain ASCII stands as RFC 2231's extended parameter beside a plain ASCII one, and never
        // as encoded words inside quotes (RFC 2047 5 forbids them in a parameter value).
        assert!(text.contains("attachment; filename=\"r_sum_ _final_.txt\";\r\n filename*=UTF-8''r%C3%A9sum%C3%A9%20%22final%22.txt\r\n"), "{text}");
        assert!(text.contains("text/plain; name=\"r_sum_ _final_.txt\";\r\n name*=UTF-8''r%C3%A9sum%C3%A9%20%22final%22.txt\r\n"), "{text}");
        assert!(text.contains("filename=\"map.pdf\"\r\n") && !text.contains("?B?") && !text.contains("?Q?") && !text.contains("?b?"), "{text}");
        let (body, read_calendar, read_files) = read(&bytes);
        assert_eq!((body.plain, read_calendar.map(|c| c.1)), (vec!["t".to_owned()], Some(calendar.text.clone())));
        // A name that holds encoded-word marks is sent as itself in the extended form and reads back as itself.
        assert!(text.contains("filename*=UTF-8''%3D%3Futf-8%3Fq%3Fx%3F%3D\r\n"), "{text}");
        assert_eq!(read_files, files);
    }

    /// Each ceiling and each rule of a part refuses with its own case, and a name or a type that would open a
    /// second header never renders.
    #[test]
    fn each_ceiling_and_each_rule_of_a_part_refuses_with_its_own_word() {
        let b = PartBounds::DEFAULT;
        let ok = file("a.txt", "text/plain", b"x");
        let calendar = |text: &[u8]| CalendarPart { method: crate::forms::CalendarMethod::Request, text: text.to_vec(), written_from: Vec::new() };
        assert_eq!(check_parts(Some(&calendar(b"BEGIN:VCALENDAR")), &vec![ok.clone(); b.attachments], &b), Ok(()));
        assert_eq!(check_parts(None, &vec![ok.clone(); b.attachments + 1], &b), Err(PartRefusal::TooManyAttachments));
        assert_eq!(check_parts(None, &[file("a.bin", "application/octet-stream", &vec![0; b.part + 1])], &b), Err(PartRefusal::PartTooLarge));
        assert_eq!(check_parts(Some(&calendar(&vec![b'x'; b.part + 1])), &[], &b), Err(PartRefusal::PartTooLarge));
        assert_eq!(check_parts(None, &vec![file("a.bin", "application/octet-stream", &vec![0; b.part]); 3], &b), Err(PartRefusal::PartsTooLarge));
        for text in [b"".as_slice(), b"\xff\xfe"] {
            assert_eq!(check_parts(Some(&calendar(text)), &[], &b), Err(PartRefusal::BadCalendarText));
        }
        let bob = to(&["bob@example.org"]);
        let long = "n".repeat(b.file_name + 1);
        let turned: Vec<String> = ['\u{200e}', '\u{200f}', '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}'].iter().map(|c| format!("invoice{c}fdp.exe")).collect();
        for name in ["", "a\r\nBcc: evil@example.org", "a\nb", "a\u{0}b", "a\u{7f}", "../a", "a\\b", ".", "..", "   ", ". .", long.as_str()].into_iter().chain(turned.iter().map(String::as_str)) {
            assert_eq!(check_parts(None, &[file(name, "text/plain", b"x")], &b), Err(PartRefusal::BadFileName), "{name:?}");
            assert!(render_parts(&draft(&bob, "m1@example.org", None, &[]), None, None, &[file(name, "text/plain", b"x")], &SendBounds::DEFAULT).is_err(), "{name:?}");
        }
        let long = format!("text/{}", "n".repeat(b.media_type));
        for kind in ["", "text", "text/", "/plain", "text/plain; charset=x", "text/plain\r\nBcc: evil@example.org", "text/pl ain", "t\u{e9}xt/plain", "a/b/c", "multipart/mixed", "message/rfc822", "Message/partial", long.as_str()] {
            assert_eq!(check_parts(None, &[file("a.txt", kind, b"x")], &b), Err(PartRefusal::BadMediaType), "{kind:?}");
        }
    }

    proptest! {
        /// Any subject and text render to bytes that read back as that subject, that text and those recipients, the
        /// same bytes every time; a subject with a control character is refused, so no value opens a second header.
        #[test]
        fn a_send_reads_back_as_its_draft(subject in "\\PC{0,120}", text in "(\\PC|\n){0,300}", control in proptest::bool::ANY) {
            let subject = if control { format!("{subject}\r\nBcc: evil@example.org") } else { subject };
            let recipients = to(&["Bob@Example.org"]);
            let references = ["p@example.org".to_owned()];
            let draft = DraftToRender { from: "me@example.org", recipients: &recipients, subject: &subject, text: &text, message_id: "m1@example.org", in_reply_to: Some("p@example.org"), references: &references, at: AT };
            let got = render(&draft, &SendBounds::DEFAULT);
            if control {
                prop_assert!(got.is_err());
                return Ok(());
            }
            let bytes = got.unwrap();
            prop_assert_eq!(&bytes, &render(&draft, &SendBounds::DEFAULT).unwrap());
            let back = parse_message_within(&bytes, &ParseBounds::DEFAULT).unwrap();
            prop_assert_eq!(back.subject, subject.trim());
            prop_assert_eq!(back.text, text);
            prop_assert_eq!(back.to, vec!["bob@example.org".to_owned()]);
            prop_assert_eq!(back.message_id.as_deref(), Some("m1@example.org"));
            prop_assert_eq!(back.in_reply_to, vec!["p@example.org".to_owned()]);
            prop_assert_eq!(back.date, Some(AT));
        }
    }
}
