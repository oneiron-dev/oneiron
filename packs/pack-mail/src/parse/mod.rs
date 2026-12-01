//! The pure readers and writers of mail bytes: values in, values out. No row, no view, no port, no clock.
//!
//! These are the SIGNATURES the rest of the pack calls; behind them sit the ports of the old engine's parsers, one
//! module each: `mime` (MIME and RFC 5322), `text` (HTML to text, charsets), `date` (RFC 2822 dates), `thread` (the
//! thread key), `reply` (who a reply goes to), `send` (the bytes of a send), `address` (the one normal form of an
//! address), `mbox` (the mbox stream reader). Charsets, base64, the RFC 2822 date and the HTML tree are read with
//! the libraries the old engine read them with (`encoding_rs`, `base64`, `chrono`, `dom_query`).

mod address;
mod date;
mod html;
mod mbox;
mod mime;
mod reply;
mod send;
mod text;
mod thread;

pub use address::{addr_spec, address_list, display_name, mailbox_address};
pub use html::{sanitize_mail_html, HtmlBounds};
pub use mbox::{mbox_messages, MboxBounds, MboxMessage, MboxReader};
pub use mime::{message_ids, raw_address_headers, AddressHeaders, MimeBody, MimeMessage, ParseBounds, ADDRESS_FIELD_BYTES};
pub use reply::{reply_recipients_checked, reply_recipients_retained, ReplyRefusal, MAX_RECIPIENTS_DEFAULT};
pub use send::{message_id_for, message_id_for_revision, SendBounds, BODY_BOUNDARY, MESSAGE_ID};

use ::base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ::base64::Engine as _;

use core_pack_api::rows::scope::Moment;
use core_pack_api::Recipient;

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
/// parts as they are after their transfer encoding is undone, joined by a blank line; else the HTML parts read as
/// text. Its attachments are described from the part tree (name, type, length, part id), without their bytes.
pub fn parse_message_within(raw: &[u8], bounds: &ParseBounds) -> Option<ParsedMessage> {
    let message = MimeMessage::parse(raw, bounds);
    if !message.has_fields() {
        return None;
    }
    let body = message.body();
    let text = if !body.plain.is_empty() { body.plain.join("\n\n") } else { html_text(&body.html.join("\n")) };
    let headers = raw_address_headers(raw);
    let normal = |list: &[String]| list.iter().filter_map(|a| normal_address(a)).collect::<Vec<_>>();
    let ids = |name: &str| message.raw_header(name).map(|v| message_ids(&v)).unwrap_or_default();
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
/// Cc. The account's own addresses are left out. A refused reply (a named group, no To left, more than
/// [`MAX_RECIPIENTS_DEFAULT`] recipients) names nobody; the refusal itself, the drafter's Cc and the ceiling handed
/// in are [`reply_recipients_checked`]'s, and a message whose lists were never kept is [`reply_recipients_retained`]'s.
pub fn reply_recipients(message: &ParsedMessage, own: &[String], to_all: bool) -> Vec<Recipient> {
    let normal = || AddressHeaders { from: message.from.clone(), reply_to: message.reply_to.clone(), to: message.to.clone(), cc: message.cc.clone() };
    let headers = if message.headers == AddressHeaders::default() { normal() } else { message.headers.clone() };
    reply_recipients_checked(&headers, own, to_all, &[], MAX_RECIPIENTS_DEFAULT).unwrap_or_default()
}

/// The RFC 5322 bytes of one draft revision. Refused with the reason when a header would carry a line break, a
/// subject or body is too long, an address is not one bare address or is named twice, or no To is named.
pub fn draft_bytes(draft: &DraftToRender<'_>) -> Result<Vec<u8>, String> {
    draft_bytes_within(draft, &SendBounds::DEFAULT)
}

/// The RFC 5322 bytes of one draft revision, its subject, body and references no larger than `bounds`.
/// The three entries that render a draft refuse with one type: the reason as text.
pub fn draft_bytes_within(draft: &DraftToRender<'_>, bounds: &SendBounds) -> Result<Vec<u8>, String> {
    send::render(draft, bounds).map_err(str::to_owned)
}

/// The RFC 5322 bytes of one draft revision with an HTML alternative beside its text (`multipart/alternative`, the
/// text first). `html` is read and written again by [`sanitize_mail_html`] first: what is sent is that canonical
/// document, and markup outside its allowlist refuses the send with what would not be sent.
pub fn draft_bytes_with_html(draft: &DraftToRender<'_>, html: &str, bounds: &SendBounds, html_bounds: &HtmlBounds) -> Result<Vec<u8>, String> {
    let html = sanitize_mail_html(html, html_bounds)?;
    send::render_with(draft, Some(&html), bounds).map_err(str::to_owned)
}

/// THE one form of an address the pack writes and compares, read from one mailbox as mail names it (`Name
/// <address>`, or an address, either with comments): lower case, by the old validator's rules ([`addr_spec`]).
/// `None`: the text names no address, or more than one.
pub fn normal_address(text: &str) -> Option<String> {
    address::normal_address(text)
}

/// Base64 in the URL alphabet without padding (how Gmail carries a message's raw bytes).
pub fn base64_url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// The bytes of base64 text in the URL alphabet (how the service carries bytes), its padding left out or whole
/// (the one or two `=` that fill the text to a multiple of four). `None`: a character of another alphabet, padding
/// inside or more of it than fills the text, or last bits that are not zero.
pub fn base64_bytes(text: &str) -> Option<Vec<u8>> {
    let bare = text.trim_end_matches('=');
    let padding = text.len() - bare.len();
    (padding == 0 || (padding <= 2 && text.len() % 4 == 0)).then(|| URL_SAFE_NO_PAD.decode(bare).ok())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The service's base64 is the URL alphabet alone, strict as the old decoder was.
    #[test]
    fn the_services_base64_is_strict() {
        assert_eq!(base64_bytes("Pz8_").as_deref(), Some(&b"???"[..]));
        assert_eq!(base64_bytes("w6k=").as_deref(), Some("\u{e9}".as_bytes()));
        for refused in ["Pz8/", "w6k=w6k=", "w6l", "Pz8_\n", "Pz8_=====", "Pz8_=", "w6k==", "w6k==="] {
            assert_eq!(base64_bytes(refused), None, "{refused}");
        }
    }

    /// A plain part is kept as it is after its transfer encoding is undone: its indentation, its runs of spaces and
    /// its blank lines stay. Attachments are described from the part tree, without their bytes.
    #[test]
    fn a_plain_part_is_kept_verbatim_and_attachments_are_described() {
        let raw = b"Message-ID: (was <old@example.org>) <real@example.org>\r\nContent-Type: multipart/mixed; boundary=XX\r\n\r\n--XX\r\nContent-Type: text/plain\r\n\r\n    indented  twice\r\n\r\n\r\n\r\nend\r\n--XX\r\nContent-Type: application/pdf; name=\"a.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nJVBERg==\r\n--XX--\r\n";
        let message = parse_message(raw).unwrap();
        assert_eq!(message.text, "    indented  twice\n\n\n\nend");
        assert_eq!(message.attachments, vec![AttachmentPart { part_id: "1".into(), name: "a.pdf".into(), content_type: "application/pdf".into(), len: 4 }]);
        assert_eq!(message.message_id.as_deref(), Some("real@example.org"));
    }

    proptest! {
        /// Any bytes written in the URL alphabet read back as themselves.
        #[test]
        fn written_bytes_read_back(bytes in proptest::collection::vec(any::<u8>(), 0..200)) {
            prop_assert_eq!(base64_bytes(&base64_url(&bytes)), Some(bytes));
        }

        /// Any bytes at all read as a message or as none, without a panic, through every reader of a message.
        #[test]
        fn any_bytes_parse_without_a_panic(raw in proptest::collection::vec(any::<u8>(), 0..512)) {
            let mut mail = b"Subject: =?utf-8?q?".to_vec();
            mail.extend_from_slice(&raw);
            let _ = parse_message(&mail);
            let _ = parse_message(&raw);
        }
    }
}
