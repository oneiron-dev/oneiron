//! Tool delivery across both protocol revisions. The envelope determines the byte
//! budget and the cursor namespace. A page and its release checks stay together.

mod release;
use super::current::Refusal;
use super::{
    CallMeta, CallParams, DoorStart, Failed, HELD_REPLIES, MIN_SLICE, MORE_TOOL, Replies,
    START_FIELD, Server, board, budget_refusal, current, cursor_of, error, fit_text,
    in_http_dispatch, line_of, page_budget_refusal, part, part_line_width, part_within,
    refused_result, sent_len, sent_width, start_on_one_line,
};
use release::{PageOrigin, PageRelease};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::{Arc, MutexGuard};

pub(super) type HeldPages = (u64, VecDeque<Arc<Held>>);

pub(super) struct Held {
    id: String,
    text: String,
    board: Option<Value>,
    release: Option<PageRelease>,
}

/// A tool error can carry a start, and a successful bare reply can still owe one.
struct Budgeted {
    reply: Value,
    start_delivered: bool,
}

impl Budgeted {
    fn new(reply: Value, extra: Option<&str>) -> Self {
        Self {
            reply,
            start_delivered: extra.is_some(),
        }
    }

    fn deliver(self, replies: &Replies) -> Value {
        if self.start_delivered {
            replies.lock_start().door = DoorStart::Done;
        }
        self.reply
    }
}

impl Replies {
    /// Fit a tool result into the reply budget. Drop the structured copy before splitting text
    /// into pages for `reply_more`.
    pub fn budgeted(&self, asked: &Value, result: Value) -> Value {
        self.budgeted_with(asked, result, None)
    }

    /// Include the start as a second text and in the structured copy when possible. For paged
    /// replies, inline readers only see the first text, so its header must carry the start.
    /// The page bodies still reconstruct the original reply byte for byte.
    pub fn budgeted_with(&self, asked: &Value, result: Value, extra: Option<&str>) -> Value {
        self.local_reply(asked, result, extra.map(Start::Inline))
    }

    /// A start already shown in the instructions can follow the first page in a second text.
    /// If the two cannot fit together, use [`Replies::budgeted_with`] instead.
    pub fn budgeted_beside(&self, asked: &Value, result: Value, start: &str) -> Value {
        self.local_reply(asked, result, Some(Start::Beside(start)))
    }

    fn local_reply(&self, asked: &Value, result: Value, start: Option<Start>) -> Value {
        let sent = Pages::legacy(self).budgeted(None, asked, result, start, PageOrigin::None);
        sent.map(|sent| sent.reply).unwrap_or_else(as_error)
    }

    /// Return the next part of a held reply, or a refusal within the same byte budget.
    pub fn more(&self, asked: &Value, cursor: &str) -> Value {
        Pages::legacy(self)
            .more(None, asked, cursor)
            .unwrap_or_else(as_error)
    }
}

fn as_error((_, message): Failed) -> Value {
    json!({"content":[{"type":"text","text":message}],"isError":true})
}

#[derive(Clone, Copy)]
enum Start<'a> {
    Inline(&'a str),
    Beside(&'a str),
}

fn with_start(mut result: Value, extra: Option<&str>) -> Value {
    let Some(extra) = extra else { return result };
    if let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) {
        content.push(json!({"type": "text", "text": extra}));
    }
    if let Some(copy) = result
        .get_mut("structuredContent")
        .and_then(Value::as_object_mut)
    {
        copy.insert(START_FIELD.into(), json!(extra));
    }
    result
}

pub(super) struct Pages<'a> {
    pub(super) replies: &'a Replies,
    current_scope: Option<String>,
}

impl<'a> Pages<'a> {
    pub(super) fn legacy(replies: &'a Replies) -> Self {
        Self {
            replies,
            current_scope: None,
        }
    }

    pub(super) fn current(server: &Server, replies: &'a Replies) -> Self {
        Self {
            replies,
            current_scope: Some(current::scope(server)),
        }
    }

    fn held(&self) -> MutexGuard<'_, HeldPages> {
        if self.current_scope.is_some() {
            self.replies.lock_pages()
        } else {
            self.replies.lock_held()
        }
    }

    /// Legacy stdio replies predate reader-bound cursors. Both HTTP revisions
    /// require a reader scope as well as a fresh release check.
    fn scope(&self, server: Option<&Server>) -> Option<Cow<'_, str>> {
        self.current_scope
            .as_deref()
            .map(Cow::Borrowed)
            .or_else(|| {
                server
                    .filter(|_| in_http_dispatch())
                    .map(|s| Cow::Owned(current::scope(s)))
            })
    }

    fn sent(&self, id: &Value, result: &Value) -> usize {
        if self.current_scope.is_some() {
            current::framed(id, result).len()
        } else {
            line_of(id, result).len()
        }
    }

    fn room(&self, id: &Value, failed: &Value) -> usize {
        let empty = json!({"content":[{"type":"text","text":""}],"isError":failed});
        self.replies.budget.saturating_sub(self.sent(id, &empty))
    }

    pub(super) fn map(&self, server: &Server, id: &Value) -> Result<Value, Failed> {
        let source = self.current_scope.as_ref().map(|_| server);
        self.budgeted(source, id, server.start_map(), None, PageOrigin::None)
            .map(|sent| sent.reply)
    }

    pub(super) fn help(
        &self,
        server: &Server,
        id: &Value,
        call: CallParams,
    ) -> Result<Value, Failed> {
        let answer = server.help(self.replies, &call)?;
        let origin = PageOrigin::Help(call);
        self.budgeted(Some(server), id, answer, None, origin)
            .map(|sent| sent.reply)
    }

    pub(super) fn ordinary(
        &self,
        server: &Server,
        id: &Value,
        mut result: Value,
        meta: Option<CallMeta>,
    ) -> Result<Value, Failed> {
        let origin = meta.map_or(PageOrigin::None, PageOrigin::Tool);
        let attach = |stream: &board::Stream, result: &mut Value| {
            if result["isError"] != false {
                return None;
            }
            let mut update = stream.build(server)?;
            update.attach(result);
            Some(update)
        };
        if in_http_dispatch() {
            // Each POST gets an independent board. Only stdio can owe a start.
            let _ = attach(&board::Stream::new(), &mut result);
            return self
                .budgeted(Some(server), id, result, None, origin)
                .map(|sent| sent.reply);
        }
        let mut board = self.replies.lock_board();
        let update = attach(&board, &mut result);
        let start = server.start_for_reply(self.replies);
        let start = start.as_ref().map(|(text, beside)| {
            if *beside {
                Start::Beside(text)
            } else {
                Start::Inline(text)
            }
        });
        let sent = self
            .budgeted(Some(server), id, result, start, origin)?
            .deliver(self.replies);
        if let Some(update) = update {
            board.sent(update, &sent);
        }
        Ok(sent)
    }

    fn budgeted(
        &self,
        server: Option<&Server>,
        id: &Value,
        result: Value,
        start: Option<Start>,
        origin: PageOrigin,
    ) -> Result<Budgeted, Failed> {
        let budget = self.replies.budget;
        let extra = start.map(|s| match s {
            Start::Inline(s) | Start::Beside(s) => s,
        });
        let text = match result
            .get("content")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
        {
            Some([only]) if budget > 0 => only.get("text").and_then(Value::as_str),
            _ => None,
        };
        let Some(text) = text else {
            return Ok(Budgeted::new(with_start(result, extra), extra));
        };
        let mut carried = with_start(result.clone(), extra);
        if self.sent(id, &carried) <= budget {
            return Ok(Budgeted::new(carried, extra));
        }
        if let Some(fields) = carried.as_object_mut() {
            fields.remove("structuredContent");
        }
        if self.sent(id, &carried) <= budget {
            return Ok(Budgeted::new(carried, extra));
        }
        drop(carried);
        self.replies.touch();
        let release = in_http_dispatch().then(|| match server {
            Some(s) => origin.capture(s),
            None => PageRelease::Unavailable,
        });
        let stamp = match self.scope(server) {
            Some(scope) => Cow::Owned(format!("{}-{scope}", self.replies.stamp)),
            None => Cow::Borrowed(self.replies.stamp.as_str()),
        };
        let failed = result.get("isError").cloned().unwrap_or(json!(false));
        let room = self.room(id, &failed);
        let mut held = self.held();
        let sequence = held.0 + 1;
        let handle = format!("r{sequence}-{stamp}");
        let minimum = part_line_width(&handle, text) + MIN_SLICE;
        let beside = if let Some(Start::Beside(start)) = start {
            let both = json!({"content":[{"type":"text","text":""},{"type":"text","text":start}],"isError":failed});
            let room = budget.saturating_sub(self.sent(id, &both));
            (room >= minimum).then_some((start, room))
        } else {
            None
        };
        let mut continuation = None;
        let content = match beside {
            Some((start, room)) => part_within(&handle, text, 0, room, None)
                .map(|first| json!([{"type":"text","text":first},{"type":"text","text":start}])),
            None => {
                let left = room.saturating_sub(minimum + sent_width(' '));
                let said = extra.map(|start| {
                    let (header, tail) = start_carried(sequence, &stamp, start, left);
                    continuation = tail;
                    header
                });
                part_within(&handle, text, 0, room, said.as_deref())
                    .map(|first| json!([{"type":"text","text":first}]))
            }
        };
        let Some(content) = content else {
            drop(held);
            if start.is_some() {
                // Retry the original result. The undelivered start stays due.
                return self.budgeted(server, id, result, None, PageOrigin::None);
            }
            return self
                .refused_word(id, "reply_budget.refused", &page_budget_refusal(budget))
                .map(|reply| Budgeted::new(reply, None));
        };
        // Publish both pages only once the envelope fits. A refusal consumes
        // neither a sequence number nor a slot in the bounded cache.
        held.0 = sequence;
        if let Some(tail) = continuation {
            held.0 += 1;
            held.1.push_back(Arc::new(tail));
        }
        let body = Held {
            id: handle,
            text: text.to_owned(),
            board: board::in_text(&result),
            release,
        };
        held.1.push_back(Arc::new(body));
        while held.1.len() > HELD_REPLIES {
            held.1.pop_front();
        }
        Ok(Budgeted::new(
            json!({"content":content,"isError":failed}),
            extra,
        ))
    }

    pub(super) fn refused_word(&self, id: &Value, word: &str, why: &str) -> Result<Value, Failed> {
        let budget = self.replies.budget;
        let whole = refused_result(why, json!({"word":word,"message":why}));
        if budget == 0 || self.sent(id, &whole) <= budget {
            return Ok(whole);
        }
        let alone = json!({"content":[{"type":"text","text":why}],"isError":true});
        if self.sent(id, &alone) <= budget {
            return Ok(alone);
        }
        if let Some(fitted) = fit_text(why, self.room(id, &json!(true))) {
            return Ok(json!({"content":[{"type":"text","text":fitted}],"isError":true}));
        }
        let base = if self.current_scope.is_some() {
            current::framed_error(id, Refusal::Params(String::new())).len()
        } else {
            error(id.clone(), (-32602, String::new())).len()
        };
        let message = fit_text(why, budget.saturating_sub(base)).unwrap_or_default();
        Err((-32602, message))
    }

    pub(super) fn reply_more(
        &self,
        server: &Server,
        id: &Value,
        call: &CallParams,
    ) -> Result<Value, Failed> {
        let cursor = cursor_of(call.arguments.as_deref());
        self.more(Some(server), id, &cursor)
    }

    fn more(&self, server: Option<&Server>, id: &Value, cursor: &str) -> Result<Value, Failed> {
        match self.next_page(server, id, cursor) {
            Ok(page) => Ok(page),
            Err(why) => self.refused_word(id, "reply_more.refused", &why),
        }
    }

    fn next_page(
        &self,
        server: Option<&Server>,
        id: &Value,
        cursor: &str,
    ) -> Result<Value, String> {
        let scope = self.scope(server);
        let current = self.current_scope.is_some();
        if current {
            self.replies.touch();
        }
        let split = cursor.rsplit_once('@');
        let parsed = split.and_then(|(name, offset)| Some((name, offset.parse::<usize>().ok()?)));
        let malformed = || {
            let what = if current {
                "page names".to_owned()
            } else if scope.is_some() {
                "part names".to_owned()
            } else {
                format!("part names (as r1-{}@12000)", self.replies.stamp)
            };
            format!(
                "reply_more.refused: {cursor:?} is no cursor: a cursor is what the first line of a {what}"
            )
        };
        if let Some(scope) = &scope {
            let (name, _) = parsed.ok_or_else(malformed)?;
            if !name.ends_with(&format!("-{scope}")) {
                return Err(format!(
                    "reply_more.refused: the cursor {cursor} names no page cut for this reader: a page goes to the seat and place it was cut for alone. Call the tool again"
                ));
            }
        }
        // Recheck and release the same immutable snapshot without holding
        // the cache lock during door calls or copying the full text per page.
        let found = split
            .and_then(|(name, _)| self.held().1.iter().find(|reply| reply.id == name).cloned());
        let missing = || {
            format!(
                "reply_more.refused: the cursor {cursor} is of a long reply this server does not hold: it holds the {HELD_REPLIES} newest, for as long as it runs. Call the tool again: its reply comes with a new cursor"
            )
        };
        if let Some(server) = server {
            if let Some(board) = found.as_ref().and_then(|reply| reply.board.as_ref())
                && !board::readable(server, board)
            {
                return Err(
                    "reply_more.refused: board no longer readable; call the tool again".into(),
                );
            }
            if in_http_dispatch() {
                let held = found.as_deref().ok_or_else(missing)?;
                let Some(release) = held.release.as_ref() else {
                    return Err("reply_more.refused: page admission can no longer be established; call the tool again".into());
                };
                release.verify(server, self.replies, &held.text)?;
            }
        }
        if !current {
            self.replies.touch();
            if server.is_some()
                && let Some(page) = &found
                && !self.held().1.iter().any(|stored| Arc::ptr_eq(stored, page))
            {
                return Err(missing());
            }
        }
        let (name, at) = parsed.ok_or_else(malformed)?;
        let reply = found.ok_or_else(missing)?;
        if !reply.text.is_char_boundary(at) {
            return Err(format!(
                "reply_more.refused: the cursor {cursor} names no part of its reply"
            ));
        }
        let text = if self.replies.budget == 0 {
            part(name, &reply.text, at, usize::MAX)
        } else {
            part_within(name, &reply.text, at, self.room(id, &json!(false)), None)
                .ok_or_else(|| budget_refusal(self.replies.budget))?
        };
        let page = json!({"content":[{"type":"text","text":text}],"isError":false});
        if server.is_some() && !in_http_dispatch() {
            self.replies.lock_board().page(cursor, &page);
        }
        Ok(page)
    }
}

/// Keep whole lines in the header and issue a separate cursor for the rest. Reading both in
/// order recovers the entire start body.
fn start_carried(sequence: u64, stamp: &str, start: &str, room: usize) -> (String, Option<Held>) {
    let whole = start_on_one_line(start, usize::MAX);
    let (head, rest) = start.split_once('\n').unwrap_or((start, ""));
    if rest.is_empty() || sent_len(&whole) <= room {
        return (whole, None);
    }
    let id = format!("r{}-{stamp}", sequence + 1);
    let head = head.replace(['\r', '\n'], " ");
    let head = head.trim_end().trim_end_matches(':');
    let total = rest.chars().count();
    let said = |end: usize| {
        let shown = &rest[..end];
        format!(
            "{head}, on this line as one JSON string (each line break written \\n), its first {} of {total} characters, whole lines; the rest, {} bytes, comes by the tool {MORE_TOOL} with {{\"cursor\":\"{id}@{end}\"}}, in parts, until 0 bytes are left: {}",
            shown.chars().count(),
            rest.len() - end,
            json!(shown)
        )
    };
    let edges: Vec<usize> = std::iter::once(0)
        .chain(rest.match_indices('\n').map(|(i, _)| i + 1))
        .filter(|e| *e < rest.len())
        .collect();
    let (mut lo, mut hi) = (0, edges.len() - 1);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if sent_len(&said(edges[mid])) <= room {
            lo = mid
        } else {
            hi = mid - 1
        }
    }
    let line = said(edges[lo]);
    let continuation = Held {
        id,
        text: rest.to_string(),
        board: None,
        release: None,
    };
    (line, Some(continuation))
}
