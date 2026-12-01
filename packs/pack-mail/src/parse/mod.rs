//! The pure readers and writers of mail bytes: values in, values out. No row, no view, no port, no clock.
//!
//! These are the SIGNATURES the rest of the pack calls; behind them sit the ports of the old engine's parsers, one
//! module each: `mime` (MIME and RFC 5322), `text` (HTML to text, charsets), `date` (RFC 2822 dates), `thread` (the
//! thread key), `reply` (who a reply goes to), `address` (the one normal form of an address).

mod address;
mod date;
mod mime;
mod reply;
mod text;
mod thread;
mod trial_rfc5322;

pub use address::{address_list, display_name};
pub use mime::{message_ids, raw_address_headers, AddressHeaders, MimeBody, MimeMessage, ParseBounds};
pub use reply::{reply_recipients_checked, ReplyRefusal};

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
    /// The address headers as the source names them, one entry per mailbox, display names kept: what a reply reads
    /// ([`reply_recipients_checked`]), so a named group is seen before it is lost.
    pub headers: AddressHeaders,
}

/// The description of one attached part: no bytes.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AttachmentPart {
    /// The part's id the way Gmail numbers parts (`"1"`, `"1.0"`): what [`MimeMessage::part_bytes`] opens.
    pub part_id: String,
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

/// A parsed message from RFC 5322 bytes, within the default bounds. `None`: the bytes are not mail (no header field).
pub fn parse_message(raw: &[u8]) -> Option<ParsedMessage> {
    parse_message_within(raw, &ParseBounds::DEFAULT)
}

/// A parsed message from RFC 5322 bytes, read no deeper and into no more parts than `bounds`. The text is the plain
/// parts joined by a blank line, else the HTML parts read as text.
pub fn parse_message_within(raw: &[u8], bounds: &ParseBounds) -> Option<ParsedMessage> {
    let message = MimeMessage::parse(raw, bounds);
    if !message.has_fields() {
        return None;
    }
    let body = message.body();
    let text = if !body.plain.is_empty() { text::tidy_text(&body.plain.join("\n\n")) } else { html_text(&body.html.join("\n")) };
    let headers = raw_address_headers(raw);
    let normal = |list: &[String]| list.iter().filter_map(|a| normal_address(a)).collect::<Vec<_>>();
    let ids = |name: &str| message.header(name).map(|v| message_ids(&v)).unwrap_or_default();
    Some(ParsedMessage {
        message_id: ids("message-id").into_iter().next(),
        in_reply_to: ids("in-reply-to"),
        references: ids("references"),
        from: normal(&headers.from),
        reply_to: normal(&headers.reply_to),
        to: normal(&headers.to),
        cc: normal(&headers.cc),
        subject: message.header("subject").unwrap_or_default(),
        date: message.header("date").as_deref().and_then(date_moment),
        text,
        attachments: body.attachments,
        headers,
    })
}

/// The text of an HTML part: the words of its elements, scripts, styles and the head left out.
pub fn html_text(html: &str) -> String {
    text::html_text(html)
}

/// The moment of an RFC 2822 date (`Tue, 01 Dec 2026 13:59:00 +0900`). `None`: it does not read as one.
pub fn date_moment(date: &str) -> Option<Moment> {
    date::moment_of(date)
}

/// The thread a message belongs to: the service's thread id, else the root of its reply chain, else itself.
pub fn thread_key(provider_thread: Option<&str>, message: &ParsedMessage, provider_id: &str) -> String {
    thread::thread_key(provider_thread, &message.references, &message.in_reply_to, message.message_id.as_deref(), provider_id)
}

/// Who a reply to `message` goes to: its Reply-To, else its sender, as To; with `to_all`, its To as To and its Cc as
/// Cc. The account's own addresses are left out. A refused reply (a named group, no To left) names nobody; the
/// refusal itself, the drafter's Cc and the ceiling are [`reply_recipients_checked`]'s.
pub fn reply_recipients(message: &ParsedMessage, own: &[String], to_all: bool) -> Vec<Recipient> {
    let normal = || AddressHeaders { from: message.from.clone(), reply_to: message.reply_to.clone(), to: message.to.clone(), cc: message.cc.clone() };
    let headers = if message.headers == AddressHeaders::default() { normal() } else { message.headers.clone() };
    reply_recipients_checked(&headers, own, to_all, &[], usize::MAX).unwrap_or_default()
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

/// THE one form of an address the pack writes and compares: trimmed, lower case, the address of a `Name <address>`
/// form. `None`: the text is no address.
pub fn normal_address(text: &str) -> Option<String> {
    address::normal_address(text)
}

/// Base64 in the URL alphabet without padding (how Gmail carries a message's raw bytes).
pub fn base64_url(bytes: &[u8]) -> String {
    trial_rfc5322::base64(bytes, trial_rfc5322::URL)
}

/// The bytes of base64 text in either alphabet, padded or not. `None`: it is not base64.
pub fn base64_bytes(text: &str) -> Option<Vec<u8>> {
    trial_rfc5322::unbase64(text)
}
