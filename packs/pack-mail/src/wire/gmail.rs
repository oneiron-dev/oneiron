// PORTED FROM crates/oneiron/src/mail_pack/gmail.rs @ fc850abbb26
//! The Gmail wire: the requests the pack makes of Gmail's REST interface and the reading of its answers. Pure:
//! values in, values out. The shapes are the old wire's: `crates/oneiron/src/mail_pack/gmail.rs` for the profile,
//! the listing, the message and the history; `crates/oneiron/src/channel_identity_provider/gmail/http.rs` for the
//! send and the search of a sent message by its Message-ID.
//!
//! A request built here names no login: the body adds the handle of the account's kept login when it calls the
//! port, and the broker places the value.

use crate::parse::{base64_bytes, base64_url};
use crate::words;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::{FarAnswer, LookUpFrame, RequestFrame};
use serde_json::{Value, json};

/// The host every request of this wire goes to.
pub const HOST: &str = "gmail.googleapis.com";

const USER: &str = "/gmail/v1/users/me";

/// The label Gmail keeps a draft under. A draft is not copied: it is not a message yet (old `gmail.rs`, `draft`).
pub const DRAFT: &str = "DRAFT";

/// The page size of the change feed (old `GMAIL_HISTORY_PAGE_SIZE`): a fact of the wire's request, not a bound on
/// work. The page size of a listing is the Setting `mail.copy.page_size`.
const HISTORY_PAGE_SIZE: u32 = 500;

/// The table of request classes of this wire: one unambiguous row per request it shapes.
pub fn requests() -> RequestTable {
    let shape = |method: &str, path: &str, class: RequestClass| RequestShape { host: HOST.into(), method: method.into(), path: format!("{USER}{path}"), class };
    RequestTable {
        shapes: vec![
            shape("GET", "/profile", RequestClass::Read),
            shape("GET", "/messages", RequestClass::Read),
            shape("GET", "/messages/*", RequestClass::Read),
            shape("GET", "/history", RequestClass::Read),
            shape("POST", "/messages/send", RequestClass::Send),
        ],
    }
}

fn get(path: &str, query: Vec<(&str, String)>) -> RequestFrame {
    RequestFrame { host: HOST.into(), method: "GET".into(), path: format!("{USER}{path}"), query: query.into_iter().map(|(k, v)| (k.to_string(), v)).collect(), ..RequestFrame::default() }
}

/// The account's profile: its address and the anchor of its change feed.
pub fn profile() -> RequestFrame {
    get("/profile", Vec::new())
}

/// One page of the ids of the account's messages, newest first. Trash and spam are left out by Gmail's default;
/// drafts by the query; `newer_than` (seconds since 1970) cuts the copy of the recent part.
pub fn list(page_size: u32, newer_than: Option<u64>, page: Option<&str>) -> RequestFrame {
    let search = newer_than.map_or("-in:drafts".to_string(), |after| format!("-in:drafts after:{after}"));
    let mut query = vec![("maxResults", page_size.to_string()), ("q", search)];
    query.extend(page.map(|p| ("pageToken", p.to_string())));
    get("/messages", query)
}

/// One page of the ids a query in Gmail's own search language finds (old `search_page`): the caller's operators,
/// grouped, beside the listing's. `None`: the query's parentheses do not balance, so one of them would close the
/// group.
pub fn search(query: &str, limit: u32, page: Option<&str>) -> Option<RequestFrame> {
    let mut open = 0i32;
    for c in query.chars() {
        open += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        if open < 0 {
            return None;
        }
    }
    let mut asked = vec![("maxResults", limit.to_string()), ("q", format!("-in:drafts ({query})"))];
    asked.extend(page.map(|p| ("pageToken", p.to_string())));
    (open == 0).then(|| get("/messages", asked))
}

/// One message, whole, as its RFC 5322 bytes. `None`: the id is not letters and digits, so it is not put in a path.
pub fn message(id: &str) -> Option<RequestFrame> {
    plain(id).then(|| get(&format!("/messages/{id}"), vec![("format", "raw".to_string())]))
}

/// One message's labels and no content: what a label change of a message the vault holds is settled from.
pub fn labels(id: &str) -> Option<RequestFrame> {
    plain(id).then(|| get(&format!("/messages/{id}"), vec![("format", "minimal".to_string())]))
}

/// The changes since `anchor`. `None`: the anchor is not a history id.
pub fn history(anchor: &str, page: Option<&str>) -> Option<RequestFrame> {
    if anchor.is_empty() || !anchor.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut query = vec![("startHistoryId", anchor.to_string()), ("maxResults", HISTORY_PAGE_SIZE.to_string())];
    query.extend(["messageAdded", "messageDeleted", "labelAdded", "labelRemoved"].map(|kind| ("historyTypes", kind.to_string())));
    query.extend(page.map(|p| ("pageToken", p.to_string())));
    Some(get("/history", query))
}

/// One send: the message's RFC 5322 bytes, in the thread it answers when it answers one. The request carries its
/// look-up ([`find_sent`] by the Message-ID the bytes carry): what is asked of the service when nobody heard the
/// send's answer.
pub fn send(raw: &[u8], thread: Option<&str>, message_id: &str) -> RequestFrame {
    let mut body = json!({ "raw": base64_url(raw) });
    if let Some(thread) = thread {
        body["threadId"] = Value::from(thread);
    }
    let headers = vec![("content-type".to_string(), "application/json".to_string())];
    RequestFrame { host: HOST.into(), method: "POST".into(), path: format!("{USER}/messages/send"), headers, body: body.to_string().into_bytes(), look_up: Some(find_sent(message_id)), ..RequestFrame::default() }
}

/// The search of the mailbox's sent mail for the Message-ID a send carried: how the old wire asked what became of
/// a send (old `channel_identity_provider/gmail/http.rs`, `search_sent`). It is asked of the send's own host with
/// the send's own login.
pub fn find_sent(message_id: &str) -> LookUpFrame {
    let query = [("q", format!("rfc822msgid:{message_id}")), ("labelIds", "SENT".to_string()), ("maxResults", "1".to_string())];
    LookUpFrame { method: "GET".into(), path: format!("{USER}/messages"), query: query.map(|(name, value)| (name.to_string(), value)).to_vec(), headers: Vec::new() }
}

/// The account as its service names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub address: String,
    pub anchor: String,
    /// How many messages the mailbox holds, when the service says.
    pub messages: Option<u64>,
}

/// One page of a listing: the ids, and the page after it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Listed {
    pub ids: Vec<String>,
    pub next: Option<String>,
}

/// One message as the service gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetched {
    pub id: String,
    pub thread: Option<String>,
    pub labels: Vec<String>,
    pub raw: Vec<u8>,
}

/// One page of the change feed.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Changes {
    pub added: Vec<String>,
    pub deleted: Vec<String>,
    /// Messages whose labels changed: each is read again (it may have left Trash, or gone).
    pub relabelled: Vec<String>,
    pub next: Option<String>,
    /// The anchor the feed has reached.
    pub anchor: Option<String>,
}

/// What the service named a sent message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub id: String,
    pub thread: Option<String>,
}

pub fn read_profile(answer: &FarAnswer) -> Result<Profile, Refusal> {
    let value = json_of(answer, "the profile")?;
    match (value.get("emailAddress").and_then(Value::as_str), value.get("historyId").and_then(id_text)) {
        (Some(address), Some(anchor)) => Ok(Profile { address: address.to_string(), anchor, messages: value.get("messagesTotal").and_then(Value::as_u64) }),
        _ => Err(unreadable("the profile names no address or no history id")),
    }
}

pub fn read_list(answer: &FarAnswer) -> Result<Listed, Refusal> {
    let value = json_of(answer, "the listing")?;
    let ids = array(&value, "messages")?.iter().map(|m| plain_id(m.get("id"))).collect::<Result<_, _>>()?;
    Ok(Listed { ids, next: text(value.get("nextPageToken")) })
}

/// The message, or `None` when the service no longer has it (404).
pub fn read_message(answer: &FarAnswer) -> Result<Option<Fetched>, Refusal> {
    if answer.status == 404 {
        return Ok(None);
    }
    let value = json_of(answer, "the message")?;
    let raw = value.get("raw").and_then(Value::as_str).and_then(base64_bytes).ok_or_else(|| unreadable("the message carries no raw bytes"))?;
    let labels = array(&value, "labelIds")?.iter().filter_map(Value::as_str).map(str::to_string).collect();
    Ok(Some(Fetched { id: plain_id(value.get("id"))?, thread: text(value.get("threadId")), labels, raw }))
}

/// The labels a message is under now, or `None` when the service no longer has it (404).
pub fn read_labels(answer: &FarAnswer) -> Result<Option<Vec<String>>, Refusal> {
    if answer.status == 404 {
        return Ok(None);
    }
    let value = json_of(answer, "the message's labels")?;
    Ok(Some(array(&value, "labelIds")?.iter().filter_map(Value::as_str).map(str::to_string).collect()))
}

/// One page of changes; refused with `mail.anchor_too_old` when the service keeps no history from the anchor (404).
/// A page with one entry that does not read (a record that is no object, a change that names no message, a page
/// token or a history id of another type) is refused whole, so that no caller moves a cursor past a change it
/// could not read.
pub fn read_history(answer: &FarAnswer) -> Result<Changes, Refusal> {
    if answer.status == 404 {
        return Err(Refusal::new(words::ANCHOR_TOO_OLD, "the mail service keeps no history from this anchor"));
    }
    let value = json_of(answer, "the history")?;
    let next = match value.get("nextPageToken") {
        None => None,
        Some(token) => Some(text(Some(token)).ok_or_else(|| unreadable("the history's page token is no text"))?),
    };
    let anchor = value.get("historyId").map(|id| id_text(id).ok_or_else(|| unreadable("the history id is no id"))).transpose()?;
    let mut changes = Changes { next, anchor, ..Changes::default() };
    for record in array(&value, "history")? {
        if !record.is_object() {
            return Err(unreadable("a record of the history is no object"));
        }
        for field in ["messagesAdded", "messagesDeleted", "labelsAdded", "labelsRemoved"] {
            let into = match field {
                "messagesAdded" => &mut changes.added,
                "messagesDeleted" => &mut changes.deleted,
                _ => &mut changes.relabelled,
            };
            for entry in array(record, field)? {
                into.push(plain_id(entry.get("message").and_then(|message| message.get("id")))?);
            }
        }
    }
    Ok(changes)
}

/// What the service named the sent message. `None`: the answer does not name it with a message id (no JSON, no
/// id, an id that is empty or is not letters and digits).
pub fn read_sent(answer: &FarAnswer) -> Option<Sent> {
    let value: Value = serde_json::from_slice(&answer.body).ok()?;
    Some(Sent { id: plain_id(value.get("id")).ok()?, thread: text(value.get("threadId")) })
}

/// The answer to [`find_sent`]: the sent message the search found, with its thread. `None` for everything else (no
/// success, no JSON, no list, an empty list, a first entry whose id is not a message id). A search that does not
/// find a message is no proof that the service did not take it, so this reader has no answer "not there".
pub fn read_found_sent(answer: &FarAnswer) -> Option<Sent> {
    if !(200..300).contains(&answer.status) {
        return None;
    }
    let value: Value = serde_json::from_slice(&answer.body).ok()?;
    let message = value.get("messages")?.as_array()?.first()?;
    Some(Sent { id: plain_id(message.get("id")).ok()?, thread: text(message.get("threadId")) })
}

/// The JSON of an answer the service gave with a 2xx status; its refusals read with the pack's words.
fn json_of(answer: &FarAnswer, what: &str) -> Result<Value, Refusal> {
    match answer.status {
        200..300 => serde_json::from_slice(&answer.body).map_err(|_| unreadable(&format!("{what} is not JSON"))),
        429 => Err(Refusal::new(words::RATE_LIMITED, "the mail service answered: too many requests")),
        403 if rate_limit_reason(&answer.body) => Err(Refusal::new(words::RATE_LIMITED, "the mail service answered: a rate limit is spent (status 403)")),
        401 | 403 => Err(Refusal::new(words::LOGIN_REFUSED, format!("the mail service refused the kept login (status {})", answer.status))),
        // A server's error passes: a word of its own, so that no caller reads it as an answer that does not read.
        status @ 500..600 => Err(Refusal::new(words::SERVICE_ERROR, format!("the mail service answered {what} with a server's error (status {status})"))),
        status => Err(unreadable(&format!("{what} was answered with status {status}"))),
    }
}

fn unreadable(why: &str) -> Refusal {
    Refusal::new(words::ANSWER_UNREADABLE, format!("the mail service's answer does not read: {why}"))
}

/// Gmail also answers a spent rate limit with 403: the error then names the reason `rateLimitExceeded` or
/// `userRateLimitExceeded`. Any other 403 is a refused login.
fn rate_limit_reason(body: &[u8]) -> bool {
    let error: Value = serde_json::from_slice(body).unwrap_or_default();
    error["error"]["errors"].as_array().is_some_and(|errors| errors.iter().any(|e| matches!(e["reason"].as_str(), Some("rateLimitExceeded" | "userRateLimitExceeded"))))
}

/// The list a field holds. An absent field is an empty list; one that is present and is no list is refused, so
/// that no caller moves a cursor past changes it could not read.
fn array<'a>(value: &'a Value, field: &str) -> Result<&'a [Value], Refusal> {
    match value.get(field) {
        None => Ok(&[]),
        Some(Value::Array(list)) => Ok(list),
        Some(_) => Err(unreadable(&format!("the field {field} is present and is no list"))),
    }
}

fn text(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).filter(|t| !t.is_empty()).map(str::to_string)
}

/// A Gmail id that is a string or a number (`historyId`).
fn id_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// A Gmail message id is letters and digits only, so it is safe in a path.
fn plain(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn plain_id(value: Option<&Value>) -> Result<String, Refusal> {
    value.and_then(Value::as_str).filter(|id| plain(id)).map(str::to_string).ok_or_else(|| unreadable("a message id is not letters and digits"))
}
