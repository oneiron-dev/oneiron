//! A LinkedIn page read as a conversation, a profile or a sign-in wall: the box's look ([`Observed`]) made into the
//! page's text, its conversation links, its messages with LinkedIn's own ids, and a profile's connection state.
//!
//! PORT of old `linkedin_connector/conversation_parse.rs` (the page-text reader, the time and date labels),
//! `normalize_keys.rs` (the thread id from an address, the bounds of a thread's and a message's id) and the profile
//! reader of `connector_call_transport.rs` (`profile_member`). The old explicit message objects came from the
//! installed tool's JSON; the box's look now carries a message row's id and sender (BA-1). Only those are handed on by
//! a pull (the fifth run): the page's text with its old fallback id is kept only for the ids a send saw before its
//! press, behind the send's refusal.

use crate::forms::{Observed, ObservedRow};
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

/// The role of the row whose subtree is the open conversation: ARIA's `log`, the role of a live record of messages.
/// The box's look names no section of a page (NAMES-GAP[browser-automation]); a live page whose conversation is not
/// one such row refuses the pull (fail closed).
pub const CONVERSATION_ROLE: &str = "log";

/// The open conversation's own part of the look (PORT of old `page_text.rs` and `normalize_keys.rs`, which read the
/// tool's section `conversation` and its references): the rows under the ONE row of role [`CONVERSATION_ROLE`],
/// deeper than it, up to the next row that is not. None when the look shows none or two: then no row of the page is a
/// participant or a message of the thread (a sidebar, a header and trailing text are never one).
pub fn conversation_part(observed: &Observed) -> Option<&[ObservedRow]> {
    let rows = &observed.rows[..observed.rows.len().min(MAX_ROWS_READ)];
    let mut heads = rows.iter().enumerate().filter(|(_, row)| row.role == CONVERSATION_ROLE && row.secret.is_none());
    let (at, head) = heads.next()?;
    if heads.next().is_some() {
        return None;
    }
    let end = rows[at + 1..].iter().position(|row| row.depth <= head.depth).map_or(rows.len(), |n| at + 1 + n);
    Some(&rows[at + 1..end])
}

/// The conversation's part (`rows`, [`conversation_part`]) as text and links, with the conversation the address names.
/// `own_member` is the seat's own profile key (its address at the platform, with or without the old prefix
/// `linkedin:member:`).
pub fn read_page(address: &str, rows: &[ObservedRow], own_member: &str) -> Page {
    let own_member = own_member.strip_prefix("linkedin:member:").unwrap_or(own_member);
    let mut page = Page { thread: thread_id_from_url(address), ..Page::default() };
    let mut lines = Vec::new();
    for row in rows.iter().take(MAX_ROWS_READ) {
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

/// The path of a LinkedIn address: an address of the origin [`ORIGIN`] or one that starts at its root (`/...`); none
/// for another host. The path ends at a query or a fragment: a marker found there names nothing.
fn linkedin_path(url: &str) -> Option<&str> {
    let url = url.trim();
    let path = match url.get(..ORIGIN.len()) {
        Some(origin) if origin.eq_ignore_ascii_case(ORIGIN) => &url[ORIGIN.len()..],
        _ if url.starts_with('/') && !url.starts_with("//") => url,
        _ => return None,
    };
    Some(&path[..path.find(['?', '#']).unwrap_or(path.len())])
}

/// The first segment of a LinkedIn address's path after `prefix` (which the path must START with).
fn segment_after<'a>(url: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = linkedin_path(url)?.strip_prefix(prefix)?;
    Some(rest[..rest.find('/').unwrap_or(rest.len())].trim())
}

/// The member key of a profile address (`https://www.linkedin.com/in/<member>/`).
pub fn profile_member(url: &str) -> Option<String> {
    segment_after(url, PROFILE_PATH).filter(|member| !member.is_empty()).map(str::to_owned)
}

/// The conversation an address names (`https://www.linkedin.com/messaging/thread/<id>/`); none for another page or
/// an id out of bounds.
pub fn thread_id_from_url(url: &str) -> Option<String> {
    normalize_thread_id(segment_after(url, THREAD_PATH)?)
}

/// The account the page shows signed in: the profile key of the navigation's own-profile link (a link named `Me`
/// or `View profile`). None when the page shows none, or two different ones: no account is assumed.
pub fn signed_in_member(observed: &Observed) -> Option<String> {
    let mut shown = observed
        .rows
        .iter()
        .take(MAX_ROWS_READ)
        .filter(|row| row.role == "link" && row.secret.is_none() && ["me", "view profile"].contains(&normalize_whitespace(&row.name).to_ascii_lowercase().as_str()))
        .filter_map(|row| row.href.as_deref().and_then(profile_member));
    let first = shown.next()?;
    shown.all(|other| other.eq_ignore_ascii_case(&first)).then_some(first)
}

/// The message box of a conversation, by its EXACT name, "Write a message…": the page has other text boxes (the
/// list's "Search messages" at its top), and words typed there would leave as a search while the press sent what the
/// composer held. Two boxes of that name are none: the words go nowhere a guess would put them.
pub fn composer(observed: &Observed) -> Option<&ObservedRow> {
    let named = |name: &str| normalize_whitespace(name).to_ascii_lowercase().trim_end_matches(['…', '.']).trim_end() == "write a message";
    let mut boxes = observed.rows.iter().take(MAX_ROWS_READ).filter(|r| r.role == "textbox" && r.press.is_none() && r.secret.is_none() && named(&r.name));
    let first = boxes.next()?;
    boxes.next().is_none().then_some(first)
}

/// The messages of the conversation's part the box ATTRIBUTES (BA-1: a row with the id the page gives its item and
/// whom it is from), with the sender's profile key (or the sender as the driver read it). None outside that part.
pub fn attributed_messages(observed: &Observed) -> Vec<(PageMessage, String)> {
    conversation_part(observed).map(conversation_items).unwrap_or_default().into_iter().flatten().collect()
}

/// The messages of the conversation's part (`rows`), in page order: `Some` with LinkedIn's own id and its sender;
/// `None` for a message the page shows with no id of the site's own (a row the box marks as an item with a blank,
/// masked or overlong id or sender, or a turn's words in page text after a time label): history that cannot be
/// identified. No id is ever made from a time label, the words or a count. A row marked secret is no message.
pub fn conversation_items(rows: &[ObservedRow]) -> Vec<Option<(PageMessage, String)>> {
    fn usable(value: Option<&str>) -> Option<&str> {
        value.filter(|value| !value.trim().is_empty() && !value.contains("[secret]")).map(str::trim)
    }
    let mut after_time_label = false;
    let mut items = Vec::new();
    for row in rows.iter().take(MAX_ROWS_READ).filter(|row| row.secret.is_none()) {
        let name = normalize_whitespace(&row.name);
        if row.item_id.is_some() || row.item_from.is_some() {
            let id = usable(row.item_id.as_deref()).and_then(normalize_message_id);
            let from = usable(row.item_from.as_deref()).map(|from| profile_member(from).unwrap_or_else(|| from.to_owned()));
            items.push(id.zip(from).map(|(id, from)| (PageMessage { sender: Some(from.clone()), id, text: name.clone() }, from)));
        } else if after_time_label && row.role == "text" && !name.is_empty() && !looks_like_linkedin_time(&name) {
            items.push(None);
        }
        after_time_label = row.role == "text" && looks_like_linkedin_time(&name);
    }
    items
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
/// id is made from the thread, the sender, the time label when it is a clock time or a date (a label that drifts,
/// `5m ago`, `today`, `yesterday`, is left out), the body and the count of equal earlier messages of the page (old
/// `fallback_message`, with old FIX 12329's case: the recipient can write the same words). The same page gives the
/// same ids.
pub fn page_messages(thread: &str, page_text: &str) -> Vec<PageMessage> {
    let lines = page_text.lines().map(normalize_whitespace).filter(|line| !line.is_empty()).take(MAX_ROWS_READ).collect::<Vec<_>>();
    let mut at = usize::from(lines.len() >= 3 && lines[0] == lines[1] && looks_like_linkedin_time(&lines[2]));
    let mut messages = Vec::new();
    let mut equal_before = std::collections::HashMap::<[String; 3], u32>::new();
    let mut id_of = |sender: Option<&String>, label: &str, body: &str| {
        let label = if lasting_time_label(label) { label } else { "" };
        let count = equal_before.entry([sender.cloned().unwrap_or_default(), label.to_owned(), body.to_owned()]).or_insert(0);
        let id = page_message_id(thread, &[sender.map_or("", String::as_str), label, body, &count.to_string()]);
        *count += 1;
        id
    };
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
                messages.push(PageMessage { sender: Some(line.clone()), id: id_of(Some(line), time, &body), text: body });
            }
            continue;
        }
        messages.push(PageMessage { sender: None, id: id_of(None, "", line), text: line.clone() });
        at += 1;
    }
    messages
}

/// The old fallback id: `fallback-` and 16 hexadecimal digits of a fingerprint of the thread and the parts.
fn page_message_id(thread: &str, parts: &[&str]) -> String {
    let mut pieces: Vec<&[u8]> = vec![thread.as_bytes()];
    pieces.extend(parts.iter().map(|part| part.as_bytes()));
    let id = Id::of(crate::purposes::PAGE_MESSAGE_ID, &pieces);
    format!("fallback-{}", core_pack_api::base::hex::encode(&id.as_bytes()[..8]))
}

/// Whether a line is one of LinkedIn's time labels: a clock time (`10:42 AM`), `today`, `yesterday`, `<n> ago`, or
/// a date (`Mar 4`, `March 4, 2025`).
pub fn looks_like_linkedin_time(value: &str) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    lasting_time_label(&lower) || lower == "today" || lower == "yesterday" || lower.contains(" ago")
}

/// Whether a time label names its moment and keeps it: a clock time or a date. `<n> ago`, `today` and `yesterday`
/// drift as the page is read again, and an id made from one would never come back.
fn lasting_time_label(value: &str) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    (lower.contains(':') && (lower.ends_with("am") || lower.ends_with("pm"))) || looks_like_linkedin_date_label(&lower)
}

fn looks_like_linkedin_date_label(lower: &str) -> bool {
    const MONTHS: &[&str] = &["jan", "january", "feb", "february", "mar", "march", "apr", "april", "may", "jun", "june", "jul", "july", "aug", "august", "sep", "sept", "september", "oct", "october", "nov", "november", "dec", "december"];
    let mut parts = lower.split_whitespace();
    let Some(month) = parts.next() else {
        return false;
    };
    if !MONTHS.contains(&month.trim_end_matches('.')) {
        return false;
    }
    let Some(day) = parts.next() else {
        return false;
    };
    if !matches!(day.trim_end_matches(',').parse::<u8>(), Ok(1..=31)) {
        return false;
    }
    match parts.next() {
        None => true,
        Some(year) if year.len() == 4 && year.parse::<u16>().is_ok() => parts.next().is_none(),
        Some(_) => false,
    }
}

/// The relationship the TARGET's own control shows between the seat and the member the profile is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Connection {
    /// Its control to connect, with the handle a press names.
    Connectable(String),
    Pending,
}

/// The state of the target's own relationship control (old `verified_connect.rs`: a missing or ambiguous state is
/// NONE, never connectable). The target is the member the profile is about: the name of the page's first heading.
/// Only a CONTROL (a button or a link) that names that member counts: `Invite <name> to connect` (connectable),
/// `Pending, click to withdraw invitation sent to <name>` (pending). A word elsewhere on the page (a `1st` in a
/// sidebar, another member's control, a bare `Connect`) proves nothing. None of them, or two: none. Connected has no
/// control of its own that names the target: it is not read from a word (a connect to a connected member presses
/// nothing: its state is not shown).
pub fn connection(observed: &Observed) -> Option<Connection> {
    let target = observed.rows.iter().take(MAX_ROWS_READ).find(|row| row.role == "heading").map(|row| normalize_whitespace(&row.name).to_ascii_lowercase()).filter(|name| !name.is_empty())?;
    let mut seen: Vec<Connection> = Vec::new();
    for row in observed.rows.iter().take(MAX_ROWS_READ).filter(|row| (row.role == "button" || row.role == "link") && row.secret.is_none()) {
        let name = normalize_whitespace(&row.name).to_ascii_lowercase();
        let state = if name == format!("invite {target} to connect") && row.press.is_some() {
            Connection::Connectable(row.target.clone())
        } else if name == format!("pending, click to withdraw invitation sent to {target}") {
            Connection::Pending
        } else {
            continue;
        };
        if !seen.contains(&state) {
            seen.push(state);
        }
    }
    (seen.len() == 1).then(|| seen.remove(0))
}
