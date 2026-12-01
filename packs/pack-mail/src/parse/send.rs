// PORTED FROM crates/oneiron/src/mail_pack/reply_mime.rs @ fc850abbb26
//! The RFC 5322 bytes of one send, rendered from one draft revision, the account's address, the act's id and the
//! moment, all handed in. The body is UTF-8 in base64 (the body writer of the old
//! `crates/oneiron/src/channel_identity_provider/mail_html.rs`, text part), so no line of the text reaches the header
//! block or passes the line limit. A header value with a control character, an over-long subject or body, a header
//! line past 998 bytes, an address that is not one bare addr-spec, a send with no To or with an address named twice
//! is refused, never cut. The same draft renders to the same bytes every time: one draft, one envelope.

use std::collections::HashSet;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::RecipientRole;

use super::address::{addr_spec, normal_address};
use super::date::date_text;
use super::DraftToRender;

/// The purpose of the id a send's Message-ID is drawn from (to be declared among the pack's purposes).
pub const MESSAGE_ID: Purpose = Purpose::new("mail.message_id");
/// The purpose of the id the boundary between a send's text and its HTML alternative is drawn from.
pub const BODY_BOUNDARY: Purpose = Purpose::new("mail.body_boundary");
/// How large one send may be. The spine may read these from Settings; [`SendBounds::DEFAULT`] holds the old numbers.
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
    pub const DEFAULT: SendBounds = SendBounds { subject: 900, body: 64 * 1024, references: 50 };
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

/// The references a reply carries: the answered message's own, each once and in their order, the answered message
/// last and once, the newest `bounds.references` kept.
pub fn reply_references(parent_references: &[String], parent_message_id: &str, bounds: &SendBounds) -> Vec<String> {
    let mut seen = HashSet::from([parent_message_id]);
    let mut references: Vec<String> = parent_references.iter().filter(|r| seen.insert(r.as_str())).cloned().collect();
    references.push(parent_message_id.to_owned());
    references.split_off(references.len().saturating_sub(bounds.references))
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

/// RFC 2047 `B` encoded words for non-ASCII header text, and for ASCII text that would read as an encoded word (it
/// holds `=?`); other ASCII passes as it is. No word passes 75 bytes.
fn encode_word(text: &str) -> String {
    if text.is_ascii() && !text.contains("=?") {
        return text.to_owned();
    }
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

/// The RFC 5322 bytes of one send. `Bcc` is written for a service that reads its envelope from the bytes and drops
/// the header (Gmail does). A reply's `References` are the draft's, each in its one form and once, the answered
/// message last and once, the newest `bounds.references` kept; a malformed one refuses the send.
pub fn render(draft: &DraftToRender<'_>, bounds: &SendBounds) -> Result<Vec<u8>, &'static str> {
    render_with(draft, None, bounds)
}

/// [`render`], with an HTML alternative beside the text when `html` is given: `html` is the canonical document
/// [`super::html::sanitize_mail_html`] wrote, sent as it is.
pub fn render_with(draft: &DraftToRender<'_>, html: Option<&str>, bounds: &SendBounds) -> Result<Vec<u8>, &'static str> {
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
    let Some(html) = html else {
        push_part(&mut out, "text/plain", text.as_bytes());
        return Ok(out.into_bytes());
    };
    // Text first, HTML second (RFC 2046 5.1.4). The boundary is drawn from both parts and holds `_`, which base64
    // never writes, so no line of a part reads as a boundary.
    let boundary = format!("=_oneiron_{}", digest_128(BODY_BOUNDARY, &[text.as_bytes(), html.as_bytes()]));
    out.push_str(&format!("Content-Type: multipart/alternative; boundary=\"{boundary}\"\r\n\r\n"));
    for (kind, bytes) in [("text/plain", text.as_bytes()), ("text/html", html.as_bytes())] {
        out.push_str(&format!("--{boundary}\r\n"));
        push_part(&mut out, kind, bytes);
    }
    out.push_str(&format!("--{boundary}--\r\n"));
    Ok(out.into_bytes())
}

/// Writes one body part: its type, then its bytes as UTF-8 in base64, [`LINE_CHARS`] characters a line, so no line
/// of it reaches the header block or passes the line limit.
fn push_part(out: &mut String, kind: &str, bytes: &[u8]) {
    out.push_str(&format!("Content-Type: {kind}; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n"));
    for line in STANDARD.encode(bytes).as_bytes().chunks(LINE_CHARS) {
        out.push_str(std::str::from_utf8(line).unwrap_or_default());
        out.push_str("\r\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse_message;
    use core_pack_api::rows::scope::Moment;
    use core_pack_api::Recipient;
    use proptest::prelude::*;

    const AT: Moment = Moment(1_796_000_000_000);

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
        let got = reply_references(&parents, "p@example.org", &SendBounds::DEFAULT);
        assert_eq!(got.len(), SendBounds::DEFAULT.references);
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
        let back = parse_message(&bytes).unwrap();
        assert_eq!(back.references, vec!["a@example.org", "b@example.org", "p@example.org"]);
        assert_eq!(back.in_reply_to, vec!["p@example.org"]);
        let bare = String::from_utf8(render(&draft(&bob, "m1@example.org", None, &[]), &SendBounds { references: 0, ..SendBounds::DEFAULT }).unwrap()).unwrap();
        assert!(!bare.contains("References"));
        assert!(render(&draft(&bob, "m1@example.org", Some("p@example.org"), &["two ids".to_owned()]), &SendBounds::DEFAULT).is_err());
        let long = format!("{}@example.org", "m".repeat(978));
        assert_eq!(render(&draft(&bob, &long, None, &[]), &SendBounds::DEFAULT), Err("a header line passes 998 bytes"));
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

    proptest! {
        /// Any subject and text render to bytes that read back as that subject, that text and those recipients, the
        /// same bytes every time; a subject with a control character is refused, so no value opens a second header.
        #[test]
        fn a_send_reads_back_as_its_draft(subject in "\\PC{0,120}", text in "\\PC{0,300}", control in proptest::bool::ANY) {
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
            let back = parse_message(&bytes).unwrap();
            prop_assert_eq!(back.subject, subject.trim());
            prop_assert_eq!(back.text, text);
            prop_assert_eq!(back.to, vec!["bob@example.org".to_owned()]);
            prop_assert_eq!(back.message_id.as_deref(), Some("m1@example.org"));
            prop_assert_eq!(back.in_reply_to, vec!["p@example.org".to_owned()]);
            prop_assert_eq!(back.date, Some(AT));
        }
    }
}
