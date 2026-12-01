//! The reads: find (the core's search through Memory's door), the list of threads and one thread. What the reader
//! may see is the view's to decide; the body cuts to the call's place and ranks only what it is handed.

use super::{MailBody, done};
use crate::forms::{AttachmentSeen, FindQuery, MessageFound, MessageSeen, ThreadQuery, ThreadRef, ThreadSeen};
use crate::{keys, kinds};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{Filter, Query, RecordBody, TABLE_RECORD};
use core_pack_api::rows::scope::{Moment, Window};
use core_pack_api::rows::store::{Batch, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeMap;

/// One message's record as a read gives it.
pub(super) fn message_seen(key: &RowKey, row: &Row) -> Option<MessageSeen> {
    let body = row.read::<RecordBody>()?;
    let field = |name: &str| body.fields.get(name).cloned().unwrap_or_default();
    let text = body.text.split_once("\n\n").map_or(body.text.as_str(), |(_, words)| words).to_string();
    let attachment = |line: &str| {
        let mut parts = line.split('\t').map(str::to_string);
        Some(AttachmentSeen { part: parts.next()?, name: parts.next()?, content_type: parts.next()?, len: parts.next()?.parse().ok()? })
    };
    let attachments = field("attachments").lines().filter_map(attachment).collect();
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

/// `mail.message.find`: the core's plain search, narrowed before any score; the hits that are messages inside the
/// call's place, by score, then the newest first.
pub(super) fn find(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: FindQuery) -> Result<Answer, Refusal> {
    let query = Query { words: Some(args.words), tables: vec![TABLE_RECORD], ..Query::default() };
    let mut found: Vec<MessageFound> = core
        .memory()
        .plain_search(view, &query)
        .into_iter()
        .filter(|hit| hit.row.kind == kinds::MESSAGE && hit.row.place.is_inside(&cx.place))
        .filter_map(|hit| message_seen(&hit.hit.row, &hit.row).map(|message| MessageFound { message, score: hit.hit.score }))
        .collect();
    found.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| b.message.date.cmp(&a.message.date)).then_with(|| a.message.message.cmp(&b.message.message)));
    found.truncate(count(body, cx, args.count));
    done(&found, Batch::new())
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
