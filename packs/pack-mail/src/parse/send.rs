// PORTED FROM crates/oneiron/src/mail_pack/reply_mime.rs @ fc850abbb26
//! The RFC 5322 bytes of one send, rendered from one draft revision, the account's address, the act's id and the
//! moment, all handed in. The body is UTF-8 in base64 (the body writer of the old
//! `crates/oneiron/src/channel_identity_provider/mail_html.rs`, text part), so no line of the text reaches the header
//! block or passes the line limit. A header value with a control character, an over-long subject or body, or an
//! address that is no address is refused, never cut. The same draft renders to the same bytes every time: one draft,
//! one envelope.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::RecipientRole;

use super::address::normal_address;
use super::base64::{encode, STANDARD};
use super::date::date_text;
use super::DraftToRender;

/// The purpose of the id a send's Message-ID is drawn from (to be declared among the pack's purposes).
pub const MESSAGE_ID: Purpose = Purpose::new("mail.message_id");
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

/// The Message-ID of the send of act `act` from the account `from`, without angle brackets: a fingerprint of the act
/// under [`MESSAGE_ID`], written in the Message-ID's own form (`<32 hex>.oneiron@<the account's domain>`). `None`:
/// `from` is no address.
pub fn message_id_for(act: &[u8], from: &str) -> Option<String> {
    let from = normal_address(from)?;
    let (_, domain) = from.rsplit_once('@')?;
    let id = Id::of(MESSAGE_ID, &[act]).to_hex();
    Some(format!("{}.oneiron@{domain}", &id[..32]))
}

/// The references a reply carries: the answered message's own, the answered message last and once, the newest
/// `bounds.references` kept.
pub fn reply_references(parent_references: &[String], parent_message_id: &str, bounds: &SendBounds) -> Vec<String> {
    let mut references: Vec<String> = parent_references.iter().filter(|r| r.as_str() != parent_message_id).cloned().collect();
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

fn push_header(out: &mut String, name: &str, value: &str) {
    out.push_str(name);
    out.push_str(": ");
    out.push_str(value);
    out.push_str("\r\n");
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
    words.iter().map(|word| format!("=?UTF-8?B?{}?=", encode(word.as_bytes(), STANDARD))).collect::<Vec<_>>().join("\r\n ")
}

/// A message id as a header writes it: no control character, no angle bracket, no space, not empty.
fn message_id_text(id: &str) -> Result<&str, &'static str> {
    let ok = !id.is_empty() && !id.chars().any(|c| c.is_control() || c.is_whitespace() || c == '<' || c == '>');
    ok.then_some(id).ok_or("a message id is malformed")
}

/// The RFC 5322 bytes of one send. `Bcc` is written for a service that reads its envelope from the bytes and drops
/// the header (Gmail does).
pub fn render(draft: &DraftToRender<'_>, bounds: &SendBounds) -> Result<Vec<u8>, &'static str> {
    let DraftToRender { from, recipients, subject, text, message_id, in_reply_to, references, at } = *draft;
    let from = normal_address(from).ok_or("the sender is no address")?;
    header_text(subject, bounds.subject)?;
    if text.len() > bounds.body {
        return Err("the body is too long");
    }
    let mut out = String::new();
    push_header(&mut out, "From", &from);
    let mut named = 0;
    for (role, name) in [(RecipientRole::To, "To"), (RecipientRole::Cc, "Cc"), (RecipientRole::Bcc, "Bcc")] {
        let addresses = recipients
            .iter()
            .filter(|r| r.role == role)
            .map(|r| normal_address(&r.address).ok_or("a recipient is no address"))
            .collect::<Result<Vec<_>, _>>()?;
        named += addresses.len();
        if !addresses.is_empty() {
            push_header(&mut out, name, &addresses.join(",\r\n "));
        }
    }
    if named == 0 {
        return Err("the send names no recipient");
    }
    push_header(&mut out, "Subject", &encode_word(subject));
    push_header(&mut out, "Date", &date_text(at));
    push_header(&mut out, "Message-ID", &format!("<{}>", message_id_text(message_id)?));
    if let Some(answered) = in_reply_to {
        push_header(&mut out, "In-Reply-To", &format!("<{}>", message_id_text(answered)?));
    }
    if !references.is_empty() {
        let skip = references.len().saturating_sub(bounds.references);
        let written = references[skip..].iter().map(|r| message_id_text(r).map(|r| format!("<{r}>"))).collect::<Result<Vec<_>, _>>()?;
        push_header(&mut out, "References", &written.join("\r\n "));
    }
    push_header(&mut out, "MIME-Version", "1.0");
    push_header(&mut out, "Content-Type", "text/plain; charset=UTF-8");
    push_header(&mut out, "Content-Transfer-Encoding", "base64");
    out.push_str("\r\n");
    let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    for line in encode(text.as_bytes(), STANDARD).as_bytes().chunks(LINE_CHARS) {
        out.push_str(std::str::from_utf8(line).unwrap_or_default());
        out.push_str("\r\n");
    }
    Ok(out.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse_message;
    use core_pack_api::rows::scope::Moment;
    use core_pack_api::Recipient;
    use proptest::prelude::*;

    #[test]
    fn one_act_gives_one_message_id_and_two_acts_two() {
        let one = message_id_for(b"act-1", "Me <me@example.org>").unwrap();
        assert_eq!(Some(one.clone()), message_id_for(b"act-1", "me@example.org"));
        assert_ne!(Some(one.clone()), message_id_for(b"act-2", "me@example.org"));
        assert!(one.ends_with(".oneiron@example.org"));
    }

    #[test]
    fn references_end_with_the_answered_message_once_and_keep_the_newest() {
        let parents: Vec<String> = (0..60).map(|n| format!("r{n}@x")).chain(["p@x".to_owned()]).collect();
        let got = reply_references(&parents, "p@x", &SendBounds::DEFAULT);
        assert_eq!(got.len(), SendBounds::DEFAULT.references);
        assert_eq!(got.last().map(String::as_str), Some("p@x"));
        assert_eq!(got.first().map(String::as_str), Some("r11@x"));
    }

    proptest! {
        /// Any subject and text render to bytes that read back as that subject, that text and those recipients, the
        /// same bytes every time; a subject with a control character is refused, so no value opens a second header.
        #[test]
        fn a_send_reads_back_as_its_draft(subject in "\\PC{0,120}", text in "\\PC{0,300}", control in proptest::bool::ANY) {
            let subject = if control { format!("{subject}\r\nBcc: evil@example.org") } else { subject };
            let recipients = [Recipient { role: RecipientRole::To, address: "Bob <Bob@Example.org>".to_owned() }];
            let references = ["p@x".to_owned()];
            let at = Moment(1_796_000_000_000);
            let draft = DraftToRender { from: "me@example.org", recipients: &recipients, subject: &subject, text: &text, message_id: "m1@example.org", in_reply_to: Some("p@x"), references: &references, at };
            let got = render(&draft, &SendBounds::DEFAULT);
            if control {
                prop_assert!(got.is_err());
                return Ok(());
            }
            let bytes = got.unwrap();
            prop_assert_eq!(&bytes, &render(&draft, &SendBounds::DEFAULT).unwrap());
            let back = parse_message(&bytes).unwrap();
            prop_assert_eq!(back.subject, subject.trim());
            prop_assert_eq!(back.text, crate::parse::text::tidy_text(&text));
            prop_assert_eq!(back.to, vec!["bob@example.org".to_owned()]);
            prop_assert_eq!(back.message_id.as_deref(), Some("m1@example.org"));
            prop_assert_eq!(back.in_reply_to, vec!["p@x".to_owned()]);
            prop_assert_eq!(back.date, Some(at));
        }
    }
}
