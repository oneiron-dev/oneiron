//! A LinkedIn page read as a conversation, a profile or a sign-in wall: the box's look ([`Observed`]) made into the
//! page's text, its conversation links, its messages with LinkedIn's own ids, and a profile's connection state.
//!
//! PORT of old `linkedin_connector/conversation_parse.rs` (the page-text reader, the time and date labels),
//! `normalize_keys.rs` (the thread id from an address, the bounds of a thread's and a message's id) and the profile
//! reader of `connector_call_transport.rs` (`profile_member`). The old explicit message objects came from the
//! installed tool's JSON; the box's look carries no attribute of a row (NAMES-GAP[browser-automation]), so a message
//! read here is the page's text with its old fallback id, made by the core's fingerprint.

use crate::forms::Observed;
use crate::page_text::normalize_whitespace;
use core_pack_api::base::fingerprint::Id;

/// The longest thread id LinkedIn's addresses carry that is taken (old `MAX_LINKEDIN_THREAD_ID_BYTES`).
pub const MAX_THREAD_ID_BYTES: usize = 256;
/// The longest message id taken (old `MAX_LINKEDIN_MESSAGE_ID_BYTES`).
pub const MAX_MESSAGE_ID_BYTES: usize = 512;
/// A ceiling on the rows of one look that are read, to keep the process alive on a hostile page (rule 5 of the
/// core's page 00; no policy: a real conversation page is far below it).
pub const MAX_ROWS_READ: usize = 100_000;
/// The path of a member's profile in a LinkedIn address.
const PROFILE_PATH: &str = "/in/";
/// The path of a conversation in a LinkedIn address.
const THREAD_PATH: &str = "/messaging/thread/";
/// The origin of LinkedIn's pages (the brief's table of outside requests: the use `session` is bound to it).
pub const ORIGIN: &str = "https://www.linkedin.com";

/// A page as this pack reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// The conversation the address names, when it names one.
    pub thread: Option<String>,
    /// The page's text: the names of its rows of text, one line each, in the tree's order.
    pub text: String,
    /// The names the conversation's profile links carry, split by whom they link to: the seat's own, then others.
    pub own_names: Vec<String>,
    pub counterparties: Vec<String>,
    /// Each other member's link name with their profile key, in page order.
    pub members: Vec<(String, String)>,
}

/// One message of a page, in page order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageMessage {
    /// The name heading its turn, when the page shows one.
    pub sender: Option<String>,
    pub id: String,
    pub text: String,
}

/// Whether the look is a page of a signed-in LinkedIn session. A page of another origin, the sign-in page, a
/// checkpoint (a second factor) or the wall a signed-out reader meets is a session that ended: the member signs in
/// again in a takeover.
pub fn signed_in(observed: &Observed) -> bool {
    let at_linkedin = observed.origin.as_deref().is_some_and(|origin| origin.eq_ignore_ascii_case(ORIGIN));
    let path = observed.address.strip_prefix(ORIGIN).unwrap_or(&observed.address);
    at_linkedin && !["/login", "/uas/login", "/checkpoint", "/authwall", "/signup"].iter().any(|wall| path.starts_with(wall))
}

/// The page as text, links and the conversation it shows. `own_member` is the seat's own profile key (its address
/// at the platform, with or without the old prefix `linkedin:member:`).
pub fn read_page(observed: &Observed, own_member: &str) -> Page {
    let own_member = own_member.strip_prefix("linkedin:member:").unwrap_or(own_member);
    let mut page = Page { thread: thread_id_from_url(&observed.address), ..Page::default() };
    let mut lines = Vec::new();
    for row in observed.rows.iter().take(MAX_ROWS_READ) {
        let name = normalize_whitespace(&row.name);
        if name.is_empty() || row.press.is_some() || row.secret.is_some() || row.role == "textbox" || row.role == "button" {
            continue;
        }
        if row.role == "link"
            && let Some(member) = row.href.as_deref().and_then(profile_member)
        {
            if member.eq_ignore_ascii_case(own_member) {
                page.own_names.push(name.clone());
            } else {
                page.counterparties.push(name.clone());
                page.members.push((name.clone(), member));
            }
        }
        lines.push(name);
    }
    page.text = lines.join("\n");
    page
}

/// The member key of a profile address (`.../in/<member>/`).
pub fn profile_member(url: &str) -> Option<String> {
    let (_, rest) = url.split_once(PROFILE_PATH)?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let member = rest[..end].trim();
    (!member.is_empty()).then(|| member.to_owned())
}

/// The conversation an address names (`.../messaging/thread/<id>/`); none for another page or an id out of bounds.
pub fn thread_id_from_url(url: &str) -> Option<String> {
    let (_, rest) = url.split_once(THREAD_PATH)?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    normalize_thread_id(&rest[..end])
}

/// A thread id trimmed; none when blank, longer than [`MAX_THREAD_ID_BYTES`] or holding whitespace or a delimiter
/// of an address (`/ ? # :`).
pub fn normalize_thread_id(thread_id: &str) -> Option<String> {
    let thread_id = thread_id.trim();
    let reserved = thread_id.bytes().any(|byte| byte.is_ascii_whitespace() || matches!(byte, b'/' | b'?' | b'#' | b':'));
    (!thread_id.is_empty() && thread_id.len() <= MAX_THREAD_ID_BYTES && !reserved).then(|| thread_id.to_owned())
}

/// A message id trimmed; none when blank or longer than [`MAX_MESSAGE_ID_BYTES`].
pub fn normalize_message_id(message_id: &str) -> Option<String> {
    let message_id = message_id.trim();
    (!message_id.is_empty() && message_id.len() <= MAX_MESSAGE_ID_BYTES).then(|| message_id.to_owned())
}

/// The messages of a conversation's page text, in page order (old `fallback_conversation_messages`). A line followed
/// by a time label heads a turn, and the lines up to the next heading are its body; a line in no turn is a message
/// of its own with no sender. A page that opens with its title twice and a time label skips the first. Each message's
/// id is made from the thread, the time label and the body (old `fallback_message`: the same page gives the same ids).
pub fn page_messages(thread: &str, page_text: &str) -> Vec<PageMessage> {
    let lines = page_text.lines().map(normalize_whitespace).filter(|line| !line.is_empty()).take(MAX_ROWS_READ).collect::<Vec<_>>();
    let mut at = usize::from(lines.len() >= 3 && lines[0] == lines[1] && looks_like_linkedin_time(&lines[2]));
    let mut messages = Vec::new();
    while at < lines.len() {
        let line = &lines[at];
        if at + 2 < lines.len() && looks_like_linkedin_time(&lines[at + 1]) {
            let time = &lines[at + 1];
            let mut end = at + 2;
            while end < lines.len() && !(end + 1 < lines.len() && looks_like_linkedin_time(&lines[end + 1])) {
                end += 1;
            }
            let body = lines[at + 2..end].join(" ");
            at = end;
            if !body.is_empty() {
                messages.push(PageMessage { sender: Some(line.clone()), id: page_message_id(thread, &[time, &body]), text: body });
            }
            continue;
        }
        messages.push(PageMessage { sender: None, id: page_message_id(thread, &[line]), text: line.clone() });
        at += 1;
    }
    messages
}

/// The old fallback id: `fallback-` and 16 hexadecimal digits of a fingerprint of the thread and the parts.
fn page_message_id(thread: &str, parts: &[&str]) -> String {
    let mut pieces: Vec<&[u8]> = vec![thread.as_bytes()];
    pieces.extend(parts.iter().map(|part| part.as_bytes()));
    let id = Id::of(crate::purposes::PAGE_MESSAGE_ID, &pieces);
    let hex: String = id.as_bytes()[..8].iter().map(|byte| format!("{byte:02x}")).collect();
    format!("fallback-{hex}")
}

/// Whether a line is one of LinkedIn's time labels: a clock time (`10:42 AM`), `today`, `yesterday`, `<n> ago`, or
/// a date (`Mar 4`, `March 4, 2025`).
pub fn looks_like_linkedin_time(value: &str) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    if lower.contains(':') && (lower.ends_with("am") || lower.ends_with("pm")) {
        return true;
    }
    lower == "today" || lower == "yesterday" || lower.contains(" ago") || looks_like_linkedin_date_label(&lower)
}

fn looks_like_linkedin_date_label(lower: &str) -> bool {
    const MONTHS: &[&str] = &["jan", "january", "feb", "february", "mar", "march", "apr", "april", "may", "jun", "june", "jul", "july", "aug", "august", "sep", "sept", "september", "oct", "october", "nov", "november", "dec", "december"];
    let mut parts = lower.split_whitespace();
    let Some(month) = parts.next() else { return false };
    if !MONTHS.contains(&month.trim_end_matches('.')) {
        return false;
    }
    let Some(day) = parts.next() else { return false };
    if !matches!(day.trim_end_matches(',').parse::<u8>(), Ok(1..=31)) {
        return false;
    }
    match parts.next() {
        None => true,
        Some(year) if year.len() == 4 && year.parse::<u16>().is_ok() => parts.next().is_none(),
        Some(_) => false,
    }
}

/// The connection a profile page shows between the seat and the member it is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connection {
    Connectable,
    Pending,
    Connected,
}

/// The connection a profile page shows (old `verified_connect.rs`: a missing or ambiguous state is NONE, never
/// `Connectable`). Pending: a control named `Pending`; connected: a row that names the first degree; connectable:
/// a control named `Connect` (or `Invite ... to connect`). Two of them at once: none.
pub fn connection(observed: &Observed) -> Option<Connection> {
    let mut seen = Vec::new();
    for row in observed.rows.iter().take(MAX_ROWS_READ) {
        let name = normalize_whitespace(&row.name).to_ascii_lowercase();
        let state = if name == "pending" || name.starts_with("pending, click to withdraw") {
            Connection::Pending
        } else if name.contains("1st degree connection") || name == "1st" {
            Connection::Connected
        } else if name == "connect" || (name.starts_with("invite ") && name.ends_with(" to connect")) {
            Connection::Connectable
        } else {
            continue;
        };
        if !seen.contains(&state) {
            seen.push(state);
        }
    }
    (seen.len() == 1).then(|| seen[0])
}
