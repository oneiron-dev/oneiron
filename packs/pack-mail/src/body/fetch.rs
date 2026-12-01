//! The fetch job, a Run of the pack's own: one bounded step per connected account; the landing of a message as a
//! record of Memory's; and a search of the service that lands what it finds.
//!
//! The rules of a step (old `crates/oneiron/src/mail_pack/importer.rs`): the service's anchor is taken before any
//! listing; the cursor is committed in the batch of the changes it covers; a message that landed once (its state
//! row is the fence) does not land again, erased or not; a message missing from a listing is not deleted, only the
//! change feed's "deleted" labels a copy; a landed message is rows and nothing else, so it starts no act; mail
//! under a skipped label (Trash, spam) is not copied.

use super::{MailBody, done, read_outside, write_context};
use crate::forms::{AccountRow, CopyState, CursorRow, FetchOutput, MessageStateRow, SearchArgs, SearchOutput};
use crate::parse::{self, ParsedMessage};
use crate::wire::gmail;
use crate::{keys, kinds, ports, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{NewRecord, RecordId, Source, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::decls::grant::powers;
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};
use std::collections::{BTreeMap, BTreeSet};

/// The sorts of request the pace counts, as places in its table of costs.
const PROFILE: usize = 0;
const LIST: usize = 1;
const MESSAGE: usize = 2;
const HISTORY: usize = 3;
const MINUTE_MS: u64 = 60_000;
const DAY_MS: u64 = 86_400_000;

pub(super) fn cursor_key(account: Id) -> RowKey {
    RowKey::by_id(kinds::TABLE_CURSOR, account)
}

/// The state row of a message, found by the id its service names it by.
pub(super) fn by_service_id(account: Id, id: &str) -> RowKey {
    RowKey::new(kinds::TABLE_MESSAGE_STATE, [&account.to_stored()[..], b"p", id.as_bytes()].concat())
}

/// The state row of a message, found by what two copies of it share: its RFC Message-ID and its words.
fn by_content(account: Id, message: &ParsedMessage) -> RowKey {
    let date = message.date.map_or(0, |d| d.0).to_be_bytes();
    let from = message.from.join(",");
    let parts: [&[u8]; 5] = [message.message_id.as_deref().unwrap_or_default().as_bytes(), from.as_bytes(), message.subject.as_bytes(), &date, message.text.as_bytes()];
    let content = Id::of(purposes::CONTENT, &[&account.to_stored()[..], &Id::of(purposes::CONTENT, &parts).to_stored()]);
    RowKey::new(kinds::TABLE_MESSAGE_STATE, [&account.to_stored()[..], b"c", &content.to_stored()].concat())
}

/// `mail.fetch`: one bounded step for each connected account the view shows. An account whose step the service
/// refuses is counted and left as it was; the others go on.
pub(super) fn run(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let mut out = FetchOutput::default();
    let mut batch = Batch::new();
    for (key, row) in view.scan(&kinds::TABLE_ACCOUNT, b"") {
        let (Some(account), Some(read)) = (Id::from_stored(&key), row.read::<AccountRow>()) else { continue };
        if !read.connected || body.setting(cx, &keys::COPY_KEEP).as_text() == Some("search_only") {
            continue;
        }
        out.accounts += 1;
        let mut landing = Landing { body, cx, view, core, account, place: row.place, batch: Batch::new(), written: BTreeSet::new(), out: FetchOutput::default() };
        match step(&mut landing, &read) {
            Ok(()) => {
                batch = batch.and(landing.batch);
                out.landed += landing.out.landed;
                out.already_here += landing.out.already_here;
                out.skipped += landing.out.skipped;
            }
            // Nothing of the refused step lands. The account's cursor keeps the word, where its person sees it
            // (`mail.account.list`), and stays where it was.
            Err(refusal) => {
                let at = cursor_key(account);
                let stored = view.get(&at);
                let cursor = CursorRow { refused_with: Some(refusal.word.clone()), ..stored.as_ref().and_then(|row| row.read()).unwrap_or_default() };
                let expected = stored.map_or(Expected::Absent, |row| Expected::Version(row.version()));
                batch = batch.expect(at.clone(), expected).put(Draft::of(at, kinds::CURSOR, row.place, &cursor));
                out.refused.push((account, refusal.word));
            }
        }
    }
    done(&out, batch)
}

/// `mail.message.search`: asks the account's service for what a query finds and lands the messages the vault does
/// not hold yet, at the account's place, at the copy's pace and behind the same fences as the job. A message under
/// a skipped label is not landed.
pub(super) fn search(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: SearchArgs) -> Result<Answer, Refusal> {
    let (stored, account) = super::account_row(cx, view, args.account)?;
    if !account.connected {
        return Err(Refusal::new(words::NOT_CONNECTED, "this account is not connected"));
    }
    let limit = args.count.unwrap_or(u32::try_from(body.number(cx, &keys::COPY_PAGE_SIZE)).unwrap_or(u32::MAX));
    let request = gmail::search(&args.query, limit, None).ok_or_else(|| Refusal::new(words::BAD_QUERY, "the query's parentheses do not balance"))?;
    let mut landing = Landing { body, cx, view, core, account: args.account, place: stored.place, batch: Batch::new(), written: BTreeSet::new(), out: FetchOutput::default() };
    let at = cursor_key(args.account);
    let kept = view.get(&at);
    let mut cursor: CursorRow = kept.as_ref().and_then(|row| row.read()).unwrap_or_default();
    let mut pace = Pace::open(body, cx, &mut cursor);
    if pace.cursor.anchor.is_none() {
        take_anchor(core, args.account, &account, &mut pace)?;
    }
    pace.spend(LIST);
    let listed = gmail::read_list(&read_outside(core, ports::LIST, request, args.account, &account)?)?;
    for id in &listed.ids {
        if !landing.from_service(id, &account, &mut pace, true)? {
            break;
        }
    }
    cursor.landed += u64::from(landing.out.landed);
    let expected = kept.map_or(Expected::Absent, |row| Expected::Version(row.version()));
    let out = SearchOutput { found: listed.ids.len() as u32, landed: landing.out.landed, already_here: landing.out.already_here };
    done(&out, landing.batch.expect(at.clone(), expected).put(Draft::of(at, kinds::CURSOR, stored.place, &cursor)))
}

/// The account's profile, read before anything else of a mailbox is asked for: the login must open the mailbox
/// the account names (old `reads_mailbox`), so that another person's mailbox is never copied under this account;
/// the service's anchor and the mailbox's size go into the cursor.
fn take_anchor(core: &dyn CoreCalls, id: Id, account: &AccountRow, pace: &mut Pace<'_>) -> Result<(), Refusal> {
    pace.spend(PROFILE);
    let profile = own_mailbox(core, id, account)?;
    (pace.cursor.anchor, pace.cursor.mailbox_holds) = (Some(profile.anchor), profile.messages);
    Ok(())
}

/// The profile of the mailbox the account's login opens, refused with `mail.wrong_mailbox` when it is not the
/// mailbox the account names.
fn own_mailbox(core: &dyn CoreCalls, id: Id, account: &AccountRow) -> Result<gmail::Profile, Refusal> {
    let profile = gmail::read_profile(&read_outside(core, ports::ANCHOR, gmail::profile(), id, account)?)?;
    match parse::normal_address(&profile.address).as_deref() == Some(account.address.as_str()) {
        true => Ok(profile),
        false => Err(Refusal::new(words::WRONG_MAILBOX, "the kept login opens another mailbox than the one this account names")),
    }
}

/// For a send: an account whose mailbox no copy step and no search has checked yet (its cursor holds no anchor) is
/// checked now, by one read of its profile; a checked account costs no request.
pub(super) fn mailbox_checked(view: &dyn View, core: &dyn CoreCalls, id: Id, account: &AccountRow) -> Result<(), Refusal> {
    let checked = view.get(&cursor_key(id)).and_then(|row| row.read::<CursorRow>()).is_some_and(|cursor| cursor.anchor.is_some());
    if checked { Ok(()) } else { own_mailbox(core, id, account).map(|_| ()) }
}

/// One account's step: the anchor first, then one page of the listing until the listing is done, then one page of
/// the change feed. The cursor goes into the same batch as what the step landed.
fn step(landing: &mut Landing<'_>, account: &AccountRow) -> Result<(), Refusal> {
    let (body, cx) = (landing.body, landing.cx);
    let at = cursor_key(landing.account);
    let stored = landing.view.get(&at);
    let mut cursor: CursorRow = stored.as_ref().and_then(|row| row.read()).unwrap_or_default();
    if cursor.rests_until.is_some_and(|until| cx.at < until) {
        return Ok(());
    }
    (cursor.rests_until, cursor.refused_with) = (None, None);
    let mut pace = Pace::open(body, cx, &mut cursor);
    let (core, id) = (landing.core, landing.account);
    let ask = move |operation, request, sort: usize, pace: &mut Pace<'_>| {
        pace.spend(sort);
        read_outside(core, operation, request, id, account)
    };
    let ended = (|| -> Result<(), Refusal> {
        if pace.cursor.anchor.is_none() {
            take_anchor(core, id, account, &mut pace)?;
        }
        if !pace.cursor.listed {
            let recent = (body.setting(cx, &keys::COPY_KEEP).as_text() == Some("recent")).then(|| (cx.at.0 / 1000).saturating_sub(body.number(cx, &keys::COPY_RECENT_DAYS) * 86_400));
            let page_size = u32::try_from(body.number(cx, &keys::COPY_PAGE_SIZE)).unwrap_or(u32::MAX);
            let listed = gmail::read_list(&ask(ports::LIST, gmail::list(page_size, recent, pace.cursor.page.as_deref()), LIST, &mut pace)?)?;
            for id in &listed.ids {
                if !landing.from_service(id, account, &mut pace, true)? {
                    return Ok(());
                }
            }
            pace.cursor.page = listed.next;
            pace.cursor.listed = pace.cursor.page.is_none();
            return Ok(());
        }
        let anchor = pace.cursor.anchor.clone().unwrap_or_default();
        let request = gmail::history(&anchor, pace.cursor.page.as_deref()).ok_or_else(|| Refusal::new(words::ANCHOR_TOO_OLD, "the kept anchor is no history id"))?;
        let changes = gmail::read_history(&ask(ports::HISTORY, request, HISTORY, &mut pace)?)?;
        for id in changes.added.iter().chain(&changes.relabelled) {
            if !landing.from_service(id, account, &mut pace, false)? {
                return Ok(());
            }
        }
        for id in &changes.deleted {
            landing.deleted_at_service(id)?;
        }
        // The anchor moves only when the feed's last page was applied: a page read again is applied from its start.
        pace.cursor.page = changes.next;
        if pace.cursor.page.is_none() {
            pace.cursor.anchor = changes.anchor.or(Some(anchor));
        }
        Ok(())
    })();
    match ended {
        Ok(()) => {}
        // The service keeps no history from the anchor: the copy starts again from a new anchor and a listing; what
        // landed stays, and its state rows keep it from landing twice.
        Err(refusal) if refusal.word == words::ANCHOR_TOO_OLD => *pace.cursor = CursorRow { minute_from: pace.cursor.minute_from, minute_units: pace.cursor.minute_units, day_from: pace.cursor.day_from, day_units: pace.cursor.day_units, day_bytes: pace.cursor.day_bytes, landed: pace.cursor.landed, ..CursorRow::default() },
        Err(refusal) if refusal.word == words::RATE_LIMITED => pace.cursor.rests_until = Some(Moment(cx.at.0 + body.number(cx, &keys::PACE_REST_AFTER_RATE_LIMIT_MS))),
        Err(refusal) => return Err(refusal),
    }
    cursor.landed += u64::from(landing.out.landed);
    let expected = stored.map_or(Expected::Absent, |row| Expected::Version(row.version()));
    landing.batch = std::mem::take(&mut landing.batch).expect(at.clone(), expected).put(Draft::of(at, kinds::CURSOR, landing.place, &cursor));
    Ok(())
}

/// The minutes the rest of a copy takes: each message not landed yet costs one read, at the copy's units a minute
/// (the estimate of the old pull request 7973, with this wire's one read a message). `None` before the first step.
pub(super) fn minutes_left(body: &MailBody, cx: &ActContext, cursor: &CursorRow) -> Option<u64> {
    let left = if cursor.listed { 0 } else { cursor.mailbox_holds?.saturating_sub(cursor.landed) };
    let cost = body.bound(cx, &keys::PACE_REQUEST_UNITS, "message", 5) as u64;
    Some((left * cost).div_ceil(body.number(cx, &keys::PACE_COPY_UNITS_A_MINUTE).max(1)))
}

/// The pace of one account's copy, as values in its cursor and keys: no timer. A window that is spent ends the
/// step and names the moment the copy rests until.
struct Pace<'a> {
    cursor: &'a mut CursorRow,
    at: Moment,
    /// What a profile, a listing, a message and a page of history cost, in the service's units.
    costs: [u64; 4],
    feed_a_minute: u64,
    copy_a_minute: u64,
    units_a_day: u64,
    bytes_a_day: u64,
}

impl<'a> Pace<'a> {
    fn open(body: &MailBody, cx: &ActContext, cursor: &'a mut CursorRow) -> Pace<'a> {
        if cx.at.0.saturating_sub(cursor.minute_from.0) >= MINUTE_MS {
            (cursor.minute_from, cursor.minute_units) = (cx.at, 0);
        }
        if cx.at.0.saturating_sub(cursor.day_from.0) >= DAY_MS {
            (cursor.day_from, cursor.day_units, cursor.day_bytes) = (cx.at, 0, 0);
        }
        let cost = |entry: &str, default: usize| body.bound(cx, &keys::PACE_REQUEST_UNITS, entry, default) as u64;
        Pace {
            cursor,
            at: cx.at,
            costs: [cost("profile", 1), cost("list", 5), cost("message", 5), cost("history", 2)],
            feed_a_minute: body.number(cx, &keys::PACE_UNITS_A_MINUTE),
            copy_a_minute: body.number(cx, &keys::PACE_COPY_UNITS_A_MINUTE),
            units_a_day: body.number(cx, &keys::PACE_UNITS_A_DAY),
            bytes_a_day: body.number(cx, &keys::PACE_MEGABYTES_A_DAY).saturating_mul(1_000_000),
        }
    }

    fn spend(&mut self, request: usize) {
        self.cursor.minute_units += self.costs[request];
        self.cursor.day_units += self.costs[request];
    }

    /// True when one more read of a message fits: the copy (a listing's messages) has its share of the minute,
    /// the change feed the whole of it. When it does not fit the copy rests until the window that is spent reopens.
    fn fits(&mut self, copying: bool) -> bool {
        let a_minute = if copying { self.copy_a_minute } else { self.feed_a_minute };
        let rests = if self.cursor.day_units + self.costs[MESSAGE] > self.units_a_day || self.cursor.day_bytes >= self.bytes_a_day {
            Some(self.cursor.day_from.0 + DAY_MS)
        } else if self.cursor.minute_units + self.costs[MESSAGE] > a_minute {
            Some(self.cursor.minute_from.0 + MINUTE_MS)
        } else {
            None
        };
        self.cursor.rests_until = rests.map(Moment).filter(|until| *until > self.at);
        rests.is_none()
    }
}

/// What one step lands for one account: the rows of its batch, and what the step already wrote in it (the view
/// is of the moment before the step).
pub(super) struct Landing<'a> {
    pub body: &'a MailBody,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
    pub account: Id,
    pub place: Place,
    pub batch: Batch,
    pub written: BTreeSet<RowKey>,
    pub out: FetchOutput,
}

impl Landing<'_> {
    fn known(&self, key: &RowKey) -> Option<MessageStateRow> {
        self.view.get(key).and_then(|row| row.read())
    }

    /// Reads one message from the service and lands it. False: the pace is spent and the step ends here.
    fn from_service(&mut self, id: &str, account: &AccountRow, pace: &mut Pace<'_>, copying: bool) -> Result<bool, Refusal> {
        let fence = by_service_id(self.account, id);
        if self.known(&fence).is_some() || self.written.contains(&fence) {
            self.out.already_here += 1;
            return Ok(true);
        }
        if !pace.fits(copying) {
            return Ok(false);
        }
        let Some(request) = gmail::message(id) else { return Ok(true) };
        pace.spend(MESSAGE);
        // Gone since it was listed: the vault never held it, so there is nothing to label.
        let Some(fetched) = gmail::read_message(&read_outside(self.core, ports::GET, request, self.account, account)?)? else { return Ok(true) };
        pace.cursor.day_bytes += fetched.raw.len() as u64;
        let skipped = self.body.setting(self.cx, &keys::COPY_SKIP_LABELS);
        if fetched.labels.iter().any(|label| skipped.as_list().is_some_and(|list| list.iter().any(|skip| skip.as_text() == Some(label)))) {
            self.out.skipped += 1;
            return Ok(true);
        }
        self.land(&[b"service", id.as_bytes()], fetched.thread.as_deref(), id, &fetched.raw, Source::ToolOutput, Some(fence))?;
        Ok(true)
    }

    /// Lands one message: a record of Memory's at the account's place, unless the vault already holds this message
    /// (the same RFC Message-ID and words); two messages that differ in either stay two. `named_by` is what makes
    /// the record one of its own: who named the message (its service, its archive) and by what.
    pub(super) fn land(&mut self, named_by: &[&[u8]], service_thread: Option<&str>, service_id: &str, raw: &[u8], source: Source, fence: Option<RowKey>) -> Result<(), Refusal> {
        let Some(message) = parse::parse_message_within(raw, &self.body.parse_bounds(self.cx)) else {
            self.out.skipped += 1;
            return Ok(());
        };
        let same = by_content(self.account, &message);
        let state = |record: Id| MessageStateRow { record, state: CopyState::Present, learned: self.cx.at };
        let record = match self.known(&same) {
            Some(known) => known.record,
            None if self.written.contains(&same) => return Ok(()),
            None => {
                let origin = Id::of(purposes::MESSAGE, &[&[&self.account.to_stored()[..]], named_by].concat()).to_stored().to_vec();
                let new = NewRecord { place: self.place, text: text_of(&message), fields: fields_of(&message, parse::thread_key(service_thread, &message, service_id)), source, level: level::PRIVATE, written_from: Vec::new(), origin };
                let (RecordId(record), put) = self.core.memory().put_record(self.view, self.body.kind(&kinds::MESSAGE), &write_context(self.cx, WriterClass::Outside), new)?;
                self.batch = std::mem::take(&mut self.batch).and(put).expect(same.clone(), Expected::Absent).put(Draft::of(same.clone(), kinds::MESSAGE_STATE, self.place, &state(record)));
                self.written.insert(same);
                self.out.landed += 1;
                record
            }
        };
        if let Some(fence) = fence {
            self.batch = std::mem::take(&mut self.batch).expect(fence.clone(), Expected::Absent).put(Draft::of(fence.clone(), kinds::MESSAGE_STATE, self.place, &state(record)));
            self.written.insert(fence);
        }
        Ok(())
    }

    /// The service deleted a message whose copy the vault keeps: the copy's state row says so in this commit, as
    /// a change another pack can hear. Mail owns this fact and judges nothing from it. With
    /// `mail.copy.forget_when_service_deletes` on, the pack also asks the core to delete the copy, by Memory's own
    /// verb as an act of its own: done at once it is "forgotten"; held for the Owner's word (a delete is one-way)
    /// the copy stays, labelled, until he says, and the job does not wait for him.
    fn deleted_at_service(&mut self, id: &str) -> Result<(), Refusal> {
        let fence = by_service_id(self.account, id);
        let Some(stored) = self.view.get(&fence) else { return Ok(()) };
        let Some(mut state) = stored.read::<MessageStateRow>().filter(|state| state.state == CopyState::Present) else { return Ok(()) };
        state.state = CopyState::DeletedAtService;
        if self.body.setting(self.cx, &keys::COPY_FORGET_WHEN_SERVICE_DELETES).as_bool() == Some(true) {
            let args = postcard::to_allocvec(&record_key(RecordId(state.record))).expect("a row's key encodes: plain data");
            match self.core.call_verb(&powers::DELETE, &ActInput { place: Some(stored.place), args, ..ActInput::default() }.encode()) {
                InnerCall::Done(_) => state.state = CopyState::Forgotten,
                InnerCall::Held(_) => state.state = CopyState::ForgetAsked,
                InnerCall::Refused(refusal) => return Err(refusal),
            }
        }
        state.learned = self.cx.at;
        self.batch = std::mem::take(&mut self.batch).expect(fence.clone(), Expected::Version(stored.version())).put(Draft::of(fence, kinds::MESSAGE_STATE, stored.place, &state));
        Ok(())
    }
}

/// The words of a message's record: what a search finds it by.
fn text_of(message: &ParsedMessage) -> String {
    format!("From: {}\nTo: {}\nSubject: {}\n\n{}", message.from.join(", "), message.to.iter().chain(&message.cc).cloned().collect::<Vec<_>>().join(", "), message.subject, message.text)
}

/// The fields of a message's record: what the reads and a reply are made from. The address headers are kept as
/// the message names them, one mailbox a line, so that a reply reads them as the old reader did (a group stays a
/// group).
fn fields_of(message: &ParsedMessage, thread: String) -> BTreeMap<String, String> {
    let list = |values: &[String]| values.join("\n");
    let mut fields = BTreeMap::from([("thread".to_string(), thread), ("subject".to_string(), message.subject.clone())]);
    let mut set = |name: &str, value: String| {
        if !value.is_empty() {
            fields.insert(name.to_string(), value);
        }
    };
    set("message_id", message.message_id.clone().unwrap_or_default());
    set("references", message.references.join(" "));
    set("from", list(&message.headers.from));
    set("reply_to", list(&message.headers.reply_to));
    set("to", list(&message.headers.to));
    set("cc", list(&message.headers.cc));
    set("date", message.date.map(|d| d.0.to_string()).unwrap_or_default());
    // One attachment a line: where it is in the message, its name, type and length. No bytes.
    set("attachments", message.attachments.iter().map(|a| format!("{}\t{}\t{}\t{}", a.part_id, a.name, a.content_type, a.len)).collect::<Vec<_>>().join("\n"));
    fields
}
