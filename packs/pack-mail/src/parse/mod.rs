//! The pure readers and writers of mail bytes: values in, values out. No row, no view, no port.
//!
//! These are the SIGNATURES the rest of the pack calls. Behind them, for now, is the trial pack's small parser
//! (`trial_rfc5322.rs`, `trial_text.rs`); the ports of the old engine's parsers (MIME and RFC 5322, HTML to text, the
//! date parser, the thread key, who a reply goes to, the bytes of a send, the mbox reader) take their place behind
//! the same signatures.

mod trial_rfc5322;
mod trial_text;

use core_pack_api::rows::scope::Moment;
use core_pack_api::{Recipient, RecipientRole};

/// One message as the pack reads it from its RFC 5322 bytes. Ids are without their angle brackets; addresses are in
/// the one form [`normal_address`] writes.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ParsedMessage {
    pub message_id: Option<String>,
    pub in_reply_to: Vec<String>,
    pub references: Vec<String>,
    pub from: Vec<String>,
    pub reply_to: Vec<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    /// The `Date` header, on the recording clock's scale (milliseconds since 1970); `None`: absent or unreadable.
    pub date: Option<Moment>,
    /// The body as plain text: its text part, or its HTML part read as text.
    pub text: String,
    pub attachments: Vec<AttachmentPart>,
}

/// The description of one attached part: no bytes.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AttachmentPart {
    pub name: String,
    pub content_type: String,
    pub len: u64,
}

/// What the RFC 5322 bytes of one send are rendered from: one draft revision, the account's address, the
/// Message-ID made for the act and the moment of the act.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftToRender<'a> {
    pub from: &'a str,
    pub recipients: &'a [Recipient],
    pub subject: &'a str,
    pub text: &'a str,
    /// Without angle brackets.
    pub message_id: &'a str,
    pub in_reply_to: Option<&'a str>,
    pub references: &'a [String],
    pub at: Moment,
}

/// A parsed message from RFC 5322 bytes. `None`: the bytes are not mail (no header block that reads).
pub fn parse_message(raw: &[u8]) -> Option<ParsedMessage> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").map(|at| (at, at + 4)).or_else(|| raw.windows(2).position(|w| w == b"\n\n").map(|at| (at, at + 2)));
    let (head, rest) = match split {
        Some((end, start)) => (&raw[..end], &raw[start..]),
        None => (raw, &raw[raw.len()..]),
    };
    let headers = trial_rfc5322::read_headers(head)?;
    let content_type = trial_rfc5322::header_value(head, "content-type").unwrap_or_default();
    let body = trial_text::decode_charset(rest, trial_text::charset_of(&content_type).as_deref()).unwrap_or_else(|| String::from_utf8_lossy(rest).into_owned());
    let text = if content_type.to_ascii_lowercase().contains("text/html") { html_text(&body) } else { trial_text::tidy_text(&body) };
    let addresses = |list: &[String]| list.iter().filter_map(|a| normal_address(a)).collect::<Vec<_>>();
    Some(ParsedMessage {
        message_id: headers.message_id,
        in_reply_to: headers.in_reply_to.into_iter().collect(),
        references: headers.references,
        from: addresses(&headers.from.into_iter().collect::<Vec<_>>()),
        reply_to: addresses(&trial_rfc5322::header_value(head, "reply-to").map(|v| vec![v]).unwrap_or_default()),
        to: addresses(&headers.to),
        cc: addresses(&headers.cc),
        subject: headers.subject.unwrap_or_default(),
        date: headers.date.as_deref().and_then(date_moment),
        text,
        attachments: Vec::new(),
    })
}

/// The text of an HTML part: the words of its elements, scripts, styles and the head left out.
pub fn html_text(html: &str) -> String {
    trial_text::html_text(html)
}

/// The moment of an RFC 2822 date (`Tue, 01 Dec 2026 13:59:00 +0900`). `None`: it does not read as one.
pub fn date_moment(date: &str) -> Option<Moment> {
    trial_rfc5322::moment_of(date)
}

/// The thread a message belongs to: the service's thread id, else the root of its reply chain, else itself.
pub fn thread_key(provider_thread: Option<&str>, message: &ParsedMessage, provider_id: &str) -> String {
    if let Some(thread) = provider_thread.filter(|t| !t.is_empty()) {
        return format!("service:{thread}");
    }
    match message.references.first().or(message.in_reply_to.first()).or(message.message_id.as_ref()) {
        Some(root) => format!("rfc:{root}"),
        None => format!("message:{provider_id}"),
    }
}

/// Who a reply to `message` goes to: its Reply-To, else its sender, as To; with `to_all`, the other recipients as
/// Cc. The account's own addresses are left out.
pub fn reply_recipients(message: &ParsedMessage, own: &[String], to_all: bool) -> Vec<Recipient> {
    let first = if message.reply_to.is_empty() { &message.from } else { &message.reply_to };
    let mut out: Vec<Recipient> = Vec::new();
    let mut add = |role: RecipientRole, address: &String| {
        if !own.contains(address) && !out.iter().any(|r| &r.address == address) {
            out.push(Recipient { role, address: address.clone() });
        }
    };
    first.iter().for_each(|a| add(RecipientRole::To, a));
    if to_all {
        message.to.iter().chain(&message.cc).for_each(|a| add(RecipientRole::Cc, a));
    }
    out
}

/// The RFC 5322 bytes of one draft revision. Refused with the reason when a header would carry a line break.
pub fn draft_bytes(draft: &DraftToRender<'_>) -> Result<Vec<u8>, &'static str> {
    let of = |role: RecipientRole| draft.recipients.iter().filter(|r| r.role == role).map(|r| r.address.clone()).collect::<Vec<_>>();
    let (to, cc, bcc) = (of(RecipientRole::To), of(RecipientRole::Cc), of(RecipientRole::Bcc));
    trial_rfc5322::render(&trial_rfc5322::Outgoing {
        from: draft.from,
        to: &to,
        cc: &cc,
        bcc: &bcc,
        subject: draft.subject,
        body: draft.text,
        message_id: draft.message_id,
        in_reply_to: draft.in_reply_to,
        references: draft.references,
        at: draft.at,
    })
}

/// The one form of an address the pack writes: trimmed, lower case, the address of a `Name <address>` form.
/// `None`: the text is no address.
pub fn normal_address(text: &str) -> Option<String> {
    let inner = match (text.rfind('<'), text.rfind('>')) {
        (Some(open), Some(close)) if open < close => &text[open + 1..close],
        _ => text,
    };
    trial_rfc5322::normal_address(inner)
}

/// Base64 in the URL alphabet without padding (how Gmail carries a message's raw bytes).
pub fn base64_url(bytes: &[u8]) -> String {
    trial_rfc5322::base64(bytes, trial_rfc5322::URL)
}

/// The bytes of base64 text in either alphabet, padded or not. `None`: it is not base64.
pub fn base64_bytes(text: &str) -> Option<Vec<u8>> {
    trial_rfc5322::unbase64(text)
}
