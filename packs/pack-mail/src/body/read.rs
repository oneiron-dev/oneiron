//! The reads: find (the core's search through Memory's door), the list of threads and one thread, the search
//! across every mailbox, and an attachment's bytes on open. What the reader may see is the view's to decide; the
//! body cuts to the call's place (the search across mailboxes alone does not) and ranks only what it is handed.

use super::{MailBody, account_row, done, read_outside};
use crate::forms::{AttachmentRef, AttachmentSeen, CopyState, FindQuery, MessageFound, MessageSeen, MessageStateRow, SearchLogRow, ThreadQuery, ThreadRef, ThreadSeen};
use crate::wire::gmail;
use crate::{keys, kinds, parse, ports, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{Filter, Query, RecordBody, RecordId, TABLE_RECORD, record_key};
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeMap;

/// The attachments a message's record describes: the one reader of the lines `fetch::fields_of` writes, one
/// attachment a line. A line that is not a part's place, a name, a type and a length describes nothing.
fn attachments_of(message: &RecordBody) -> Vec<AttachmentSeen> {
    let attachment = |line: &str| match line.split('\t').collect::<Vec<_>>()[..] {
        [part, name, content_type, len] => Some(AttachmentSeen { part: part.into(), name: name.into(), content_type: content_type.into(), len: len.parse().ok()? }),
        _ => None,
    };
    message.fields.get("attachments").map(|lines| lines.split('\n').filter_map(attachment).collect()).unwrap_or_default()
}

/// One message's record as a read gives it.
pub(super) fn message_seen(key: &RowKey, row: &Row) -> Option<MessageSeen> {
    let body = row.read::<RecordBody>()?;
    let field = |name: &str| body.fields.get(name).cloned().unwrap_or_default();
    let text = body.text.split_once("\n\n").map_or(body.text.as_str(), |(_, words)| words).to_string();
    let attachments = attachments_of(&body);
    Some(MessageSeen { message: Id::from_stored(&key.key)?, thread: field("thread"), from: field("from"), subject: field("subject"), date: field("date").parse().ok().map(Moment), text, attachments })
}

fn count(body: &MailBody, cx: &ActContext, asked: Option<u32>) -> usize {
    asked.map_or(body.number(cx, &keys::LIST_DEFAULT_COUNT) as usize, |n| n as usize)
}

/// The messages inside the call's place, as the narrowed view gives them.
fn messages(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Vec<MessageSeen> {
    let filter = Filter { kinds: vec![kinds::MESSAGE], inside: Some(cx.place), written: Window::ALWAYS };
    core.memory().read_rows(view, &TABLE_RECORD, &filter, 0).into_iter().filter_map(|seen| message_seen(&seen.key, &seen.row)).collect()
}

/// The core's plain search, narrowed before any score: the hits that are messages, inside `within` when a place
/// is named, by score, then the newest first.
fn found(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: FindQuery, within: Option<Place>) -> Vec<MessageFound> {
    let query = Query { words: Some(args.words), tables: vec![TABLE_RECORD], ..Query::default() };
    let mut found: Vec<MessageFound> = core
        .memory()
        .plain_search(view, &query)
        .into_iter()
        .filter(|hit| hit.row.kind == kinds::MESSAGE && within.is_none_or(|place| hit.row.place.is_inside(&place)))
        .filter_map(|hit| message_seen(&hit.hit.row, &hit.row).map(|message| MessageFound { message, score: hit.hit.score }))
        .collect();
    found.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| b.message.date.cmp(&a.message.date)).then_with(|| a.message.message.cmp(&b.message.message)));
    found.truncate(count(body, cx, args.count));
    found
}

/// `mail.message.find`: the messages inside the call's place that the words find.
pub(super) fn find(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: FindQuery) -> Result<Answer, Refusal> {
    done(&found(body, cx, view, core, args, Some(cx.place)), Batch::new())
}

/// `mail.search.organisation`: the same search with no cut to a place: every mailbox the caller's own scope
/// reaches (the view still decides what the caller may see; the pack widens nothing). It is refused, naming the
/// Setting that lets it through, until the Owner switches `mail.search.organisation_wide` on. Each use writes
/// its log row (who, when, how many hits; no word of the query) in the commit that answers it.
pub(super) fn organisation(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: FindQuery) -> Result<Answer, Refusal> {
    if body.setting(cx, &keys::SEARCH_ORGANISATION_WIDE).as_bool() != Some(true) {
        return Err(Refusal::new(words::ORGANISATION_SEARCH_OFF, format!("the search across every mailbox is off; the Setting {} lets it through (a risky Setting: the Owner changes it)", keys::SEARCH_ORGANISATION_WIDE)));
    }
    let found = found(body, cx, view, core, args, None);
    let key = RowKey::by_id(kinds::TABLE_SEARCH_LOG, cx.act);
    let log = SearchLogRow { by: cx.actor.id, at: cx.at, hits: found.len() as u32 };
    done(&found, Batch::new().expect(key.clone(), Expected::Absent).put(Draft::of(key, kinds::SEARCH_LOG, cx.place, &log)))
}

/// `mail.thread.list`: the threads of the messages inside the call's place, the newest first.
pub(super) fn thread_list(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ThreadQuery) -> Result<Answer, Refusal> {
    let mut threads: BTreeMap<String, ThreadSeen> = BTreeMap::new();
    for message in messages(cx, view, core) {
        let newest = message.date.unwrap_or(Moment(0));
        let thread = threads.entry(message.thread.clone()).or_insert(ThreadSeen { thread: message.thread, subject: message.subject.clone(), messages: 0, newest });
        thread.messages += 1;
        if newest > thread.newest {
            (thread.newest, thread.subject) = (newest, message.subject);
        }
    }
    let mut threads: Vec<ThreadSeen> = threads.into_values().collect();
    threads.sort_by(|a, b| b.newest.cmp(&a.newest).then_with(|| a.thread.cmp(&b.thread)));
    threads.truncate(count(body, cx, args.count));
    done(&threads, Batch::new())
}

/// `mail.thread.read`: the messages of one thread, the oldest first.
pub(super) fn thread_read(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ThreadRef) -> Result<Answer, Refusal> {
    let mut thread: Vec<MessageSeen> = messages(cx, view, core).into_iter().filter(|message| message.thread == args.thread).collect();
    thread.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.message.cmp(&b.message)));
    done(&thread, Batch::new())
}

/// `mail.attachment.read`: the bytes of one attachment of a message the caller is shown inside the call's place,
/// read from the message's service now (old `crates/oneiron/src/mail_pack/attachments.rs`: fetched when opened).
/// The message is read again whole and the part cut out of it; nothing is kept. Only a part the message's record
/// describes as an attachment is opened (never its text or a container of parts), and it is read from an occurrence
/// the service still holds. A message out of reach, a message the service no longer has and a part that is not
/// there are answered alike.
pub(super) fn attachment(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: AttachmentRef) -> Result<Answer, Refusal> {
    let none = || Refusal::new(words::NO_SUCH_ATTACHMENT, "no such attachment of a message shown here");
    let record = core.memory().read_row(view, &record_key(RecordId(args.message))).filter(|row| row.kind == kinds::MESSAGE && row.place.is_inside(&cx.place)).ok_or_else(none)?;
    if !record.read::<RecordBody>().is_some_and(|message| attachments_of(&message).iter().any(|described| described.part == args.part)) {
        return Err(none());
    }
    // Where the service keeps the message: a state row that names this record by the service's id and is present.
    let (account, service_id) = view
        .scan(&kinds::TABLE_MESSAGE_STATE, b"")
        .into_iter()
        .filter(|(key, row)| key.get(33..35) == Some(b"/p".as_slice()) && row.read::<MessageStateRow>().is_some_and(|state| state.record == args.message && state.state == CopyState::Present))
        .find_map(|(key, _)| Some((Id::from_stored(&key[..33])?, String::from_utf8(key[35..].to_vec()).ok()?)))
        .ok_or_else(none)?;
    let (_, account_row) = account_row(cx, view, account)?;
    // Opened only from a connected account whose login opens the account's own mailbox now: the profile is read
    // at every open.
    if !account_row.connected {
        return Err(Refusal::new(words::NOT_CONNECTED, "the account this message was copied from is not connected"));
    }
    super::fetch::own_mailbox(core, account, &account_row)?;
    let request = gmail::message(&service_id).ok_or_else(none)?;
    let fetched = gmail::read_message(&read_outside(core, ports::GET, request, account, &account_row)?)?.ok_or_else(none)?;
    let bytes = parse::MimeMessage::parse(&fetched.raw, &body.parse_bounds(cx)).part_bytes(&args.part).ok_or_else(none)?;
    done(&bytes, Batch::new())
}
