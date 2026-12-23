//! The fetch job, a Run of the pack's own: one bounded step per connected account; the landing of a message as a
//! record of Memory's; and a search of the service that lands what it finds.
//!
//! The rules of a step (old `crates/oneiron/src/mail_pack/importer.rs`): the service's anchor is taken before any
//! listing; the cursor is committed in the batch of the changes it covers; a message that landed once (its state
//! row is the fence) does not land again, erased or not; a message missing from a listing is not deleted, only the
//! change feed's "deleted" labels a copy; a landed message is rows and nothing else, so it starts no act; mail
//! under a skipped label (Trash, spam) is not copied by the job, and no draft is; a message the vault holds whose
//! labels change is asked for again and its copy's state follows; a lost anchor starts the listing again, then settles,
//! by the service's own answer for each, the copies that listing did not name; every request is counted against
//! the pace before it is made.

use super::{MailBody, account_key, done, read_outside, write_context};
use crate::forms::{AccountRow, CopyState, CursorRow, FetchOutput, MessageStateRow, SearchArgs, SearchOutput};
use crate::parse::{self, ParseBounds, ParsedMessage};
use crate::wire::gmail;
use crate::{keys, kinds, ports, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{
    NewRecord, RecordBody, RecordId, Source, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::decls::grant::powers;
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};
use std::collections::{BTreeMap, BTreeSet};

/// The sorts of request the pace counts, as places in the table of what each costs.
const PROFILE: usize = 0;
const LIST: usize = 1;
const MESSAGE: usize = 2;
const HISTORY: usize = 3;
const LABELS: usize = 4;
/// What each sort of request costs where a set value of `mail.pace.request_units` names no entry for it: the key's
/// own default table.
const COSTS: [(&str, usize); 5] = crate::declaration::defaults::REQUEST_UNITS;
const MINUTE_MS: u64 = 60_000;
const DAY_MS: u64 = 86_400_000;
pub(super) fn cursor_key(account: Id) -> RowKey {
    RowKey::by_id(kinds::TABLE_CURSOR, account)
}

/// The state row of a message, found by the id its service names it by.
pub(super) fn by_service_id(account: Id, id: &str) -> RowKey {
    RowKey::new(kinds::TABLE_MESSAGE_STATE, [&account.to_stored()[..], b"/p", id.as_bytes()].concat())
}

/// The state row of a message, found by what two copies of it share (old `landing.rs`: the exact Message-ID and
/// the content, "without merging distinct messages"): its Message-ID, who wrote it and to whom, where a reply
/// goes and the chain it answers in (a reply is routed by them), its subject, date and words, and the name, type
/// and bytes of each attached part.
fn by_content(account: Id, message: &ParsedMessage, raw: &[u8], bounds: &ParseBounds) -> RowKey {
    let date = message.date.map_or(0, |d| d.0).to_be_bytes();
    let (from, to, cc) = (message.from.join(","), message.to.join(","), message.cc.join(","));
    let mime = (!message.attachments.is_empty()).then(|| parse::MimeMessage::parse(raw, bounds));
    let attached: Vec<u8> = message.attachments.iter().flat_map(|part| {
        let bytes = mime.as_ref().and_then(|mime| mime.part_bytes(&part.part_id)).unwrap_or_default();
        Id::of(purposes::CONTENT, &[part.name.as_bytes(), part.content_type.as_bytes(), &bytes]).to_stored()
    }).collect();
    let (reply_to, answers, chain) = (message.reply_to.join(","), message.in_reply_to.join(" "), message.references.join(" "));
    let parts: [&[u8]; 11] = [message.message_id.as_deref().unwrap_or_default().as_bytes(), from.as_bytes(), to.as_bytes(), cc.as_bytes(), message.subject.as_bytes(), &date, message.text.as_bytes(), &attached, reply_to.as_bytes(), answers.as_bytes(), chain.as_bytes()];
    let content = Id::of(purposes::CONTENT, &[&account.to_stored()[..], &Id::of(purposes::CONTENT, &parts).to_stored()]);
    RowKey::new(kinds::TABLE_MESSAGE_STATE, [&account.to_stored()[..], b"/c", &content.to_stored()].concat())
}

/// The state row that leads from a record an archive's import deleted to the one it put in its place, found by the
/// old record's id ([`Landing::keep_handed_in`]).
fn by_old_record(record: Id) -> RowKey {
    RowKey::by_id(kinds::TABLE_MESSAGE_STATE, record)
}

/// The record that took the place of `record`, where one did: a reply drafted before then names the old one.
pub(super) fn in_place_of(view: &dyn View, record: Id) -> Option<Id> {
    let led: MessageStateRow = view.get(&by_old_record(record))?.read()?;
    Some(led.record)
}

/// `mail.fetch`: one bounded step for each connected account. The pack's own job copies every account its act
/// reaches; every other caller (a person, a machine, another pack that holds the power) calls it by hand and copies
/// the accounts inside the call's place, and an account of another place is not counted, its login is not used and
/// its id is not answered. While no row of the Owner's speaks about the class, the Gate holds a machine's call and
/// another pack's nested call for a person before this body runs (an actor with no role starts at "always ask");
/// a row of the Owner's at the vault about the class takes that start's place, and such a call then runs with no
/// person, by hand. An account whose step the service refuses is counted and named with the word ([`step`]); the
/// others go on.
pub(super) fn run(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let mut out = FetchOutput::default();
    let mut batch = Batch::new();
    let by_hand = !cx.is_own_act_of(&crate::PACK);
    for (key, row) in view.scan(&kinds::TABLE_ACCOUNT, b"") {
        let (Some(account), Some(read)) = (Id::from_stored(&key), row.read::<AccountRow>()) else { continue };
        if !read.connected || (by_hand && !row.place.is_inside(&cx.place)) || body.setting(cx, &keys::COPY_KEEP).as_text() == Some("search_only") {
            continue;
        }
        out.accounts += 1;
        let mut landing = Landing::new(body, cx, view, core, account, row.place);
        step(&mut landing, &read);
        batch = batch.and(landing.batch);
        out.landed += landing.out.landed;
        out.already_here += landing.out.already_here;
        out.skipped += landing.out.skipped;
        out.refused.extend(landing.out.refused);
    }
    done(&out, batch)
}

/// `mail.message.search`: asks the account's service for what a query finds and lands the messages the vault does
/// not hold yet, at the account's place, at the copy's pace and behind the same fences as the job. The service leaves
/// Trash and spam out of a search that does not name them, so what a search finds there was asked for: it lands, though
/// the copy skips that label. While the account rests the search is refused and the service is asked nothing; a search
/// the service answers "too many requests" stores the account's rest. A search the minute's units stop, before its
/// listing or in the middle of its landing, answers with the rest as well: it never reads as "the service found
/// nothing".
pub(super) fn search(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: SearchArgs) -> Result<Answer, Refusal> {
    let (stored, account) = super::account_row(cx, view, args.account)?;
    if !account.connected {
        return Err(Refusal::new(words::NOT_CONNECTED, "this account is not connected"));
    }
    let limit = args.count.unwrap_or(u32::try_from(body.number(cx, &keys::COPY_PAGE_SIZE)).unwrap_or(u32::MAX));
    let request = gmail::search(&args.query, limit, None).ok_or_else(|| Refusal::new(words::BAD_QUERY, "the query's parentheses do not balance"))?;
    let mut landing = Landing {
        asked_for: true,
        ..Landing::new(body, cx, view, core, args.account, stored.place)
    };
    let at = cursor_key(args.account);
    let kept = view.get(&at);
    let mut cursor: CursorRow = kept.as_ref().and_then(|row| row.read()).unwrap_or_default();
    // A person's search is refused inside a rest the service itself set ("too many requests"). The copy's own
    // spent minute or day does not hold it: new mail still reads while a big mailbox copies (the old pull request
    // 7782).
    if cursor.rests_until.is_some_and(|until| cx.at < until) && cursor.refused_with == Some(words::RATE_LIMITED) {
        return Err(Refusal::new(words::RATE_LIMITED, "this account rests: the mail service answered \"too many requests\", until the moment its cursor names"));
    }
    let mut pace = Pace { by_hand: true, ..Pace::open(body, cx, &mut cursor) };
    let (mut found, mut rests_until) = (0, None);
    // True when the search went through; false when the minute's units were spent before it did.
    let ended = (|| -> Result<bool, Refusal> {
        if !check_mailbox(core, args.account, &account, &mut pace)? || !pace.take(LIST, false) {
            return Ok(false);
        }
        let listed = gmail::read_list(&read_outside(core, ports::LIST, request, args.account, &account)?)?;
        found = listed.ids.len() as u32;
        for id in &listed.ids {
            if !landing.from_service(id, &account, &mut pace, true)? {
                return Ok(false);
            }
        }
        Ok(true)
    })();
    match ended {
        Ok(true) => {}
        // The units of the minute are spent: the caller is told the moment the window reopens.
        Ok(false) => rests_until = pace.cursor.rests_until.or(Some(Moment(pace.cursor.minute_from.0 + MINUTE_MS))),
        // The rest is committed with what the search landed before the limit, and the caller is told at once.
        Err(refusal) if refusal.word == words::RATE_LIMITED => {
            rests_until = Some(rest_after_limit(body, cx));
            (pace.cursor.rests_until, pace.cursor.refused_with) = (rests_until, Some(words::RATE_LIMITED));
        }
        Err(refusal) => return Err(refusal),
    }
    cursor.landed += u64::from(landing.out.landed);
    let expected = kept.map_or(Expected::Absent, |row| Expected::Version(row.version()));
    let out = SearchOutput { found, landed: landing.out.landed, already_here: landing.out.already_here, rests_until };
    done(&out, landing.batch.expect(at.clone(), expected).put(Draft::of(at, kinds::CURSOR, stored.place, &cursor)))
}

fn rest_after_limit(body: &MailBody, cx: &ActContext) -> Moment {
    Moment(cx.at.0 + body.number(cx, &keys::PACE_REST_AFTER_RATE_LIMIT_MS))
}

/// The account's profile, read first at every use of the login (each step of the copy, each search): the login
/// must open the mailbox the account names (old `reads_mailbox`), so that another person's mailbox is never copied
/// under this account. A saved anchor proves nothing for the login of now: a kept login can be rotated under the
/// same handle, and no row of mail's changes then. The first profile gives the cursor its anchor, before any
/// listing; each gives the mailbox's size. False: the pace is spent, nothing was asked.
fn check_mailbox(core: &dyn CoreCalls, id: Id, account: &AccountRow, pace: &mut Pace<'_>) -> Result<bool, Refusal> {
    if !pace.take(PROFILE, !pace.cursor.listed) {
        return Ok(false);
    }
    let profile = own_mailbox(core, id, account)?;
    pace.cursor.mailbox_holds = profile.messages;
    pace.cursor.anchor.get_or_insert(profile.anchor);
    Ok(true)
}

/// The profile of the mailbox the account's login opens, refused with `mail.wrong_mailbox` when it is not the
/// mailbox the account names. A send and the open of an attachment call it directly, at every use.
pub(super) fn own_mailbox(core: &dyn CoreCalls, id: Id, account: &AccountRow) -> Result<gmail::Profile, Refusal> {
    let profile = gmail::read_profile(&read_outside(core, ports::ANCHOR, gmail::profile(), id, account)?)?;
    match parse::normal_address(&profile.address).as_deref() == Some(account.address.as_str()) {
        true => Ok(profile),
        false => Err(Refusal::new(words::WRONG_MAILBOX, "the kept login opens another mailbox than the one this account names")),
    }
}

/// The refusals of a step that last until a person mends their cause: the login opens another mailbox; a page the
/// service gave does not read. The account rests after one, as after a rate limit. A server's passing error
/// (`mail.service_error`) is not one: it is counted and the next firing asks again.
const LASTING: [Name; 2] = [words::WRONG_MAILBOX, words::ANSWER_UNREADABLE];

/// `base` with the pace's counts of `spent`: what a step's requests cost is kept whatever the step ends in.
fn with_counts(base: CursorRow, spent: &CursorRow) -> CursorRow {
    CursorRow { minute_from: spent.minute_from, minute_units: spent.minute_units, day_from: spent.day_from, day_units: spent.day_units, day_bytes: spent.day_bytes, ..base }
}

/// One account's step. The cursor goes into the same batch as what the step landed.
fn step(landing: &mut Landing<'_>, account: &AccountRow) {
    let (body, cx) = (landing.body, landing.cx);
    let at = cursor_key(landing.account);
    let stored = landing.view.get(&at);
    let kept: CursorRow = stored.as_ref().and_then(|row| row.read()).unwrap_or_default();
    if kept.rests_until.is_some_and(|until| cx.at < until) {
        return;
    }
    let mut cursor = CursorRow { rests_until: None, refused_with: None, ..kept.clone() };
    landing.settle_asked();
    let mut pace = Pace::open(body, cx, &mut cursor);
    match landing.turn(account, &mut pace) {
        Ok(()) => {}
        // The service keeps no history from the anchor: the copy starts again from a new anchor and a listing; what
        // landed stays, and its state rows keep it from landing twice. After the listing the copies it did not
        // name are settled ([`Landing::settle_relist`]).
        Err(refusal) if refusal.word == words::ANCHOR_TOO_OLD => *pace.cursor = with_counts(CursorRow { relist_since: Some(cx.at), landed: pace.cursor.landed, ..CursorRow::default() }, pace.cursor),
        Err(refusal) if refusal.word == words::RATE_LIMITED => (pace.cursor.rests_until, pace.cursor.refused_with) = (Some(rest_after_limit(body, cx)), Some(words::RATE_LIMITED)),
        // Nothing of a step refused with any other word lands, and the cursor stays where it was. It keeps the
        // word, where the account's person sees it (`mail.account.list`), and what the step's requests cost;
        // after a refusal that lasts the account rests, so that the firings inside the rest ask nothing.
        Err(refusal) => {
            let rests_until = LASTING.contains(&refusal.word).then(|| rest_after_limit(body, cx));
            *pace.cursor = with_counts(CursorRow { rests_until, refused_with: Some(refusal.word.clone()), ..kept }, pace.cursor);
            (landing.batch, landing.out) = (Batch::new(), FetchOutput { refused: vec![(landing.account, refusal.word)], ..FetchOutput::default() });
        }
    }
    cursor.landed += u64::from(landing.out.landed);
    let expected = stored.map_or(Expected::Absent, |row| Expected::Version(row.version()));
    landing.batch = std::mem::take(&mut landing.batch).expect(at.clone(), expected).put(Draft::of(at, kinds::CURSOR, landing.place, &cursor));
}

/// The minutes the rest of a copy takes: each message not landed yet costs one read, at the copy's units a minute
/// (the estimate of the old pull request 7973, with this wire's one read a message). `None` before the first step.
pub(super) fn minutes_left(body: &MailBody, cx: &ActContext, cursor: &CursorRow) -> Option<u64> {
    let left = if cursor.listed { 0 } else { cursor.mailbox_holds?.saturating_sub(cursor.landed) };
    let cost = body.bound(cx, &keys::PACE_REQUEST_UNITS, COSTS[MESSAGE].0, COSTS[MESSAGE].1) as u64;
    Some((left * cost).div_ceil(body.number(cx, &keys::PACE_COPY_UNITS_A_MINUTE).max(1)))
}

/// The pace of one account's copy, as values in its cursor and keys: no timer. A window that is spent ends the
/// step and names the moment the copy rests until.
struct Pace<'a> {
    cursor: &'a mut CursorRow,
    at: Moment,
    /// What each sort of request costs, in the service's units.
    costs: [u64; 5],
    /// A person's search: it is counted, and the copy's own share of the minute and its day do not hold it.
    by_hand: bool,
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
        Pace {
            cursor,
            at: cx.at,
            by_hand: false,
            costs: COSTS.map(|(entry, default)| body.bound(cx, &keys::PACE_REQUEST_UNITS, entry, default) as u64),
            feed_a_minute: body.number(cx, &keys::PACE_UNITS_A_MINUTE),
            copy_a_minute: body.number(cx, &keys::PACE_COPY_UNITS_A_MINUTE),
            units_a_day: body.number(cx, &keys::PACE_UNITS_A_DAY),
            bytes_a_day: body.number(cx, &keys::PACE_MEGABYTES_A_DAY).saturating_mul(1_000_000),
        }
    }

    /// True when one more request of this sort fits, and it is then counted: the copy (the anchor, a listing and
    /// its messages, the settling) has its share of the minute, the change feed the whole of it. When it does not
    /// fit, nothing is asked and the copy rests until the window that is spent reopens.
    fn take(&mut self, request: usize, copying: bool) -> bool {
        let (cost, a_minute) = (self.costs[request], if copying && !self.by_hand { self.copy_a_minute } else { self.feed_a_minute });
        let rests = if !self.by_hand && (self.cursor.day_units + cost > self.units_a_day || self.cursor.day_bytes >= self.bytes_a_day) {
            Some(self.cursor.day_from.0 + DAY_MS)
        } else if self.cursor.minute_units + cost > a_minute {
            Some(self.cursor.minute_from.0 + MINUTE_MS)
        } else {
            (self.cursor.minute_units, self.cursor.day_units) = (self.cursor.minute_units + cost, self.cursor.day_units + cost);
            None
        };
        // A person's search that fits leaves the copy's own rest as it stands.
        if !self.by_hand || rests.is_some() {
            self.cursor.rests_until = rests.map(Moment).filter(|until| *until > self.at);
        }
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
    /// The state rows this step wrote for what it landed, each with the record it points to.
    written: BTreeMap<RowKey, Id>,
    /// The state rows of the copies this step labelled as deleted at the service.
    gone: BTreeSet<RowKey>,
    /// Set while a listing follows a lost anchor: the moment the anchor was lost.
    relist_since: Option<Moment>,
    /// Set for a person's search: what it finds lands, whatever label the copy skips.
    asked_for: bool,
    /// The records the vault held already of the messages an archive gave ([`Landing::keep_handed_in`]).
    handed_in: BTreeSet<Id>,
    pub out: FetchOutput,
}

impl<'a> Landing<'a> {
    pub(super) fn new(body: &'a MailBody, cx: &'a ActContext, view: &'a dyn View, core: &'a dyn CoreCalls, account: Id, place: Place) -> Landing<'a> {
        Landing {
            body,
            cx,
            view,
            core,
            account,
            place,
            batch: Batch::new(),
            written: BTreeMap::new(),
            gone: BTreeSet::new(),
            relist_since: None,
            asked_for: false,
            handed_in: BTreeSet::new(),
            out: FetchOutput::default(),
        }
    }

    fn known(&self, key: &RowKey) -> Option<MessageStateRow> {
        self.view.get(key).and_then(|row| row.read())
    }

    /// The start of the keys of the account's state rows by the service's ids: one row an occurrence.
    fn occurrences(&self) -> Vec<u8> {
        [&self.account.to_stored()[..], b"/p"].concat()
    }

    fn skips(&self, labels: &[String]) -> bool {
        let skipped = self.body.setting(self.cx, &keys::COPY_SKIP_LABELS);
        labels.iter().any(|label| skipped.as_list().is_some_and(|list| list.iter().any(|skip| skip.as_text() == Some(label))))
    }

    /// True when the pack's own act is shown no such record. A call by hand (a person's, a machine's) may be
    /// shown less than is there, so it never says "gone".
    fn record_gone(&self, record: Id) -> bool {
        self.cx.is_own_act_of(&crate::PACK) && self.core.memory().read_row(self.view, &record_key(RecordId(record))).is_none()
    }

    /// One changed state row in the step's batch, expected as the view showed it.
    fn put_state(&mut self, key: RowKey, stored: &Row, state: &MessageStateRow) {
        self.batch = std::mem::take(&mut self.batch).expect(key.clone(), Expected::Version(stored.version())).put(Draft::of(key, kinds::MESSAGE_STATE, stored.place, state));
    }

    /// What the step does this time: the profile first (the mailbox check, and the first time the anchor); then one page of the listing until the listing is done
    /// (and, after a lost anchor, the settling); then one page of the change feed.
    fn turn(&mut self, account: &AccountRow, pace: &mut Pace<'_>) -> Result<(), Refusal> {
        let (body, cx, core, id) = (self.body, self.cx, self.core, self.account);
        if !check_mailbox(core, id, account, pace)? {
            return Ok(());
        }
        let page = pace.cursor.page.clone();
        if let (Some(since), Some(from)) = (pace.cursor.relist_since, pace.cursor.settled_to.clone()) {
            return self.settle_relist(since, &from, account, pace);
        }
        if !pace.cursor.listed {
            self.relist_since = pace.cursor.relist_since;
            let token = page.as_deref();
            let recent = (body.setting(cx, &keys::COPY_KEEP).as_text() == Some("recent")).then(|| (cx.at.0 / 1000).saturating_sub(body.number(cx, &keys::COPY_RECENT_DAYS) * 86_400));
            let page_size = u32::try_from(body.number(cx, &keys::COPY_PAGE_SIZE)).unwrap_or(u32::MAX);
            if !pace.take(LIST, true) {
                return Ok(());
            }
            let listed = gmail::read_list(&read_outside(core, ports::LIST, gmail::list(page_size, recent, token), id, account)?)?;
            for id in &listed.ids {
                if !self.from_service(id, account, pace, true)? {
                    return Ok(());
                }
            }
            pace.cursor.page = listed.next;
            // The last page of a listing that followed a lost anchor starts the settling; of any other, ends it.
            match (pace.cursor.page.is_none(), self.relist_since) {
                (true, Some(_)) => pace.cursor.settled_to = Some(String::new()),
                (done, _) => pace.cursor.listed = done,
            }
            return Ok(());
        }
        let anchor = pace.cursor.anchor.clone().unwrap_or_default();
        let request = gmail::history(&anchor, page.as_deref()).ok_or_else(|| Refusal::new(words::ANCHOR_TOO_OLD, "the kept anchor is no history id"))?;
        if !pace.take(HISTORY, false) {
            return Ok(());
        }
        let changes = gmail::read_history(&read_outside(core, ports::HISTORY, request, id, account)?)?;
        // Where the last step stopped inside this page: what it applied is committed, and is not asked for again.
        // The feed only grows at its end, so the entries before these counts are the ones already applied.
        let (mut added, mut relabelled) = pace.cursor.feed_done;
        let mut spent = false;
        for id in changes.added.iter().skip(added as usize) {
            if !self.from_service(id, account, pace, false)? {
                spent = true;
                break;
            }
            added += 1;
        }
        // Every restoration of the page is staged before any of its deletes, so that a record one occurrence came
        // back to is not forgotten for another occurrence that left on the same page.
        let (mut asked, mut left) = (BTreeSet::new(), Vec::new());
        for id in changes.relabelled.iter().skip(relabelled as usize) {
            if spent {
                break;
            }
            if asked.insert(id) {
                match self.relabelled(id, account, pace)? {
                    None => spent = true,
                    Some(true) => left.push(id),
                    Some(false) => {}
                }
            }
            relabelled += u32::from(!spent);
        }
        for id in left {
            self.deleted_at_service(id)?;
        }
        // A window that did not pay for the whole page keeps its place in it, committed with what it applied.
        if spent {
            pace.cursor.feed_done = (added, relabelled);
            return Ok(());
        }
        for id in &changes.deleted {
            self.deleted_at_service(id)?;
        }
        // The anchor moves only when the feed's last page was applied to its end.
        (pace.cursor.page, pace.cursor.feed_done) = (changes.next, (0, 0));
        if pace.cursor.page.is_none() {
            pace.cursor.anchor = changes.anchor.or(Some(anchor));
        }
        Ok(())
    }

    /// Reads one message from the service and lands it. False: the pace is spent and the step ends here.
    fn from_service(&mut self, id: &str, account: &AccountRow, pace: &mut Pace<'_>, copying: bool) -> Result<bool, Refusal> {
        let fence = by_service_id(self.account, id);
        if self.written.contains_key(&fence) {
            self.out.already_here += 1;
            return Ok(true);
        }
        if let Some(stored) = self.view.get(&fence) {
            self.out.already_here += 1;
            // In a listing after a lost anchor, a copy the listing names is marked as seen: the settling after it
            // asks the service only for the copies no page named. A copy labelled as deleted that the listing
            // names came back while the history was lost: by the service's own answer it is present again (a
            // copy that was erased or forgotten keeps its fence).
            if let (Some(since), Some(state)) = (self.relist_since, stored.read::<MessageStateRow>()) {
                match state.state {
                    CopyState::Present if state.learned < since => self.put_state(fence, &stored, &MessageStateRow { learned: self.cx.at, ..state }),
                    CopyState::DeletedAtService if !self.record_gone(state.record) => match self.held_at_service(id, account, pace, copying)? {
                        None => return Ok(false),
                        Some(true) => self.restore(fence, &stored, state),
                        Some(false) => {}
                    },
                    _ => {}
                }
            }
            return Ok(true);
        }
        let Some(request) = gmail::message(id) else { return Ok(true) };
        if !pace.take(MESSAGE, copying) {
            return Ok(false);
        }
        // Gone since it was listed: the vault never held it, so there is nothing to label.
        let Some(fetched) = gmail::read_message(&read_outside(self.core, ports::GET, request, self.account, account)?)? else { return Ok(true) };
        pace.cursor.day_bytes += fetched.raw.len() as u64;
        // A draft is not a message yet (the old importer's rule): when it is sent the change feed names it again.
        if (!self.asked_for && self.skips(&fetched.labels))
            || fetched.labels.iter().any(|label| label == gmail::DRAFT)
        {
            self.out.skipped += 1;
            return Ok(true);
        }
        self.land(&[b"service", id.as_bytes()], fetched.thread.as_deref(), id, &fetched.raw, Source::ToolOutput, Some(fence))?;
        Ok(true)
    }

    /// Asks the service whether it still holds a message outside the skipped labels. `None`: the pace is spent.
    fn held_at_service(&mut self, id: &str, account: &AccountRow, pace: &mut Pace<'_>, copying: bool) -> Result<Option<bool>, Refusal> {
        let Some(request) = gmail::labels(id) else { return Ok(Some(true)) };
        if !pace.take(LABELS, copying) {
            return Ok(None);
        }
        let labels = gmail::read_labels(&read_outside(self.core, ports::GET, request, self.account, account)?)?;
        Ok(Some(labels.is_some_and(|labels| !self.skips(&labels))))
    }

    /// The change feed says a message's labels changed. One the vault does not hold is read and landed as any
    /// other. One it holds is asked for its labels alone (old `importer.rs`, the label change of a held message):
    /// gone or under a skipped label (moved to Trash, to spam), its copy left the service, and the caller labels
    /// it after the page's restorations (`Some(true)`); back from there, its copy is present again at once, when
    /// its record is still there (a copy whose record was erased keeps its label and is asked nothing).
    /// `None`: the pace is spent and the step ends here.
    fn relabelled(&mut self, id: &str, account: &AccountRow, pace: &mut Pace<'_>) -> Result<Option<bool>, Refusal> {
        let fence = by_service_id(self.account, id);
        let Some(stored) = self.view.get(&fence).filter(|_| !self.gone.contains(&fence)) else { return Ok(self.from_service(id, account, pace, false)?.then_some(false)) };
        let Some(state) = stored.read::<MessageStateRow>().filter(|state| state.state == CopyState::Present || (state.state == CopyState::DeletedAtService && !self.record_gone(state.record))) else { return Ok(Some(false)) };
        match (self.held_at_service(id, account, pace, false)?, state.state) {
            (None, _) => Ok(None),
            (Some(false), CopyState::Present) => Ok(Some(true)),
            (Some(true), CopyState::DeletedAtService) => {
                self.restore(fence, &stored, state);
                Ok(Some(false))
            }
            _ => Ok(Some(false)),
        }
    }

    /// A copy labelled as deleted at the service is present again. The step remembers the row as one it wrote, so
    /// that [`Landing::shared`] counts it as a live occurrence of its record.
    fn restore(&mut self, fence: RowKey, stored: &Row, state: MessageStateRow) {
        self.put_state(fence.clone(), stored, &MessageStateRow { state: CopyState::Present, learned: self.cx.at, ..state });
        self.written.insert(fence, state.record);
    }

    /// After the listing that followed a lost anchor (old `importer.rs::settle_relist`): each copy the vault holds
    /// as present that no page of the listing named is asked for at the service by its id, a page's worth a step,
    /// in the order of the ids. One the service no longer holds, or holds under a skipped label, is labelled as
    /// the change feed would have labelled it; absence from the listing alone labels nothing.
    fn settle_relist(&mut self, since: Moment, from: &str, account: &AccountRow, pace: &mut Pace<'_>) -> Result<(), Refusal> {
        let (start, page_size) = (self.occurrences().len(), self.body.number(self.cx, &keys::COPY_PAGE_SIZE) as usize);
        let unlisted = |(key, row): (Vec<u8>, Row)| {
            let id = String::from_utf8(key[start..].to_vec()).ok().filter(|id| id.as_str() > from)?;
            row.read::<MessageStateRow>().filter(|state| state.state == CopyState::Present && state.learned < since).map(|_| id)
        };
        let asked: Vec<String> = self.view.scan(&kinds::TABLE_MESSAGE_STATE, &self.occurrences()).into_iter().filter_map(unlisted).take(page_size).collect();
        for id in &asked {
            match self.held_at_service(id, account, pace, true)? {
                None => return Ok(()),
                Some(false) => self.deleted_at_service(id)?,
                Some(true) => {}
            }
            pace.cursor.settled_to = Some(id.clone());
        }
        if asked.len() < page_size {
            (pace.cursor.relist_since, pace.cursor.settled_to, pace.cursor.listed) = (None, None, true);
        }
        Ok(())
    }

    /// Lands one message: a record of Memory's at the account's place, unless the vault already holds this message
    /// ([`by_content`]: two messages that differ in anything it reads stay two). A second copy lands no record
    /// and still gets its own state row by the service's id, so that its later delete is seen. `named_by` is what
    /// makes the record one of its own: who named the message (its service, its archive) and by what.
    pub(super) fn land(&mut self, named_by: &[&[u8]], service_thread: Option<&str>, service_id: &str, raw: &[u8], source: Source, fence: Option<RowKey>) -> Result<(), Refusal> {
        let bounds = self.body.parse_bounds(self.cx);
        let Some(message) = parse::parse_message_within(raw, &bounds) else {
            self.out.skipped += 1;
            return Ok(());
        };
        let same = by_content(self.account, &message, raw, &bounds);
        let state = |record: Id| MessageStateRow { record, state: CopyState::Present, learned: self.cx.at };
        let record = match self.known(&same).map(|known| known.record).or_else(|| self.written.get(&same).copied()) {
            Some(record) => {
                // An archive gives it too ([`Landing::keep_handed_in`]).
                if source != Source::ToolOutput {
                    self.handed_in.insert(record);
                }
                record
            }
            None => {
                let origin = Id::of(purposes::MESSAGE, &[&[&self.account.to_stored()[..]], named_by].concat()).to_stored().to_vec();
                // What the account's own service gave is written FROM the account's row, which stands: no batch puts
                // it. An archive is a file a person handed in: its messages name no account, whatever they say.
                let given = source == Source::ToolOutput;
                let new = NewRecord {
                    place: self.place,
                    text: text_of(&message),
                    fields: fields_of(&message, parse::thread_key(service_thread, &message, service_id)),
                    source,
                    level: level::PRIVATE,
                    written_from: given.then(|| account_key(self.account)).into_iter().collect(),
                    origin,
                    occurred: None,
                };
                let (RecordId(record), put) = self.core.memory().put_record_in_batch(
                    self.view,
                    self.body.kind(&kinds::MESSAGE),
                    &write_context(self.cx, WriterClass::Outside),
                    new,
                    &Batch::new(),
                )?;
                self.batch = std::mem::take(&mut self.batch).and(put).expect(same.clone(), Expected::Absent).put(Draft::of(same.clone(), kinds::MESSAGE_STATE, self.place, &state(record)));
                self.written.insert(same, record);
                self.out.landed += 1;
                record
            }
        };
        if let Some(fence) = fence {
            self.batch = std::mem::take(&mut self.batch).expect(fence.clone(), Expected::Absent).put(Draft::of(fence.clone(), kinds::MESSAGE_STATE, self.place, &state(record)));
            self.written.insert(fence, record);
        }
        Ok(())
    }

    /// The end of an archive's stretch: a message of it that the account's own service had given is kept for the
    /// person who handed it in. Its record is written from the account's row and goes with the erase of that row,
    /// and a record keeps its sources for good. So a record with the same words and fields, written from nothing,
    /// takes its place, and it is deleted in the same batch: the message is found once, before that erase and after
    /// it. The state rows that named the old record name the new one, and one more, by the old record's id, leads
    /// to it ([`in_place_of`]).
    ///
    /// Left as it stands: a record that names no source, and one the caller is not shown (erased, deleted, put
    /// away). So a message that was erased by itself stays erased.
    pub(super) fn keep_handed_in(&mut self) -> Result<(), Refusal> {
        let (cx, view, memory) = (self.cx, self.view, self.core.memory());
        let writer = write_context(cx, WriterClass::Outside);
        let account = account_key(self.account);
        let mut kept = BTreeMap::new();
        for old in std::mem::take(&mut self.handed_in) {
            let key = record_key(RecordId(old));
            let sources = memory.sources_of(view, &key);
            let given = sources.is_some_and(|sources| sources.shown.contains(&account));
            let stands = memory.read_row(view, &key).filter(|_| given);
            let Some(body) = stands.and_then(|row| row.read::<RecordBody>()) else {
                continue;
            };
            let named_by: [&[u8]; 3] = [&self.account.to_stored(), b"handed in", &old.to_stored()];
            let new = NewRecord {
                place: self.place,
                text: body.text,
                fields: body.fields,
                source: Source::Imported,
                level: body.level,
                written_from: Vec::new(),
                origin: Id::of(purposes::MESSAGE, &named_by).to_stored().to_vec(),
                occurred: None,
            };
            let kind = self.body.kind(&kinds::MESSAGE);
            let (RecordId(record), put) = memory.put_record(view, kind, &writer, new)?;
            let state = MessageStateRow {
                record,
                state: CopyState::Present,
                learned: cx.at,
            };
            let led = by_old_record(old);
            // The delete stands first: the Gate looks up each of its steps from the start of the batch.
            self.batch = memory
                .delete_own_kind(view, &writer, &key)?
                .and(std::mem::take(&mut self.batch))
                .and(put)
                .expect(led.clone(), Expected::Absent)
                .put(Draft::of(led, kinds::MESSAGE_STATE, self.place, &state));
            kept.insert(old, record);
        }
        if kept.is_empty() {
            return Ok(());
        }
        for (key, row) in view.scan(&kinds::TABLE_MESSAGE_STATE, &self.account.to_stored()) {
            let Some(state) = row.read::<MessageStateRow>() else {
                continue;
            };
            match kept.get(&state.record) {
                // A copy whose delete waits for the Owner's word stays with the old record: that one is gone, and
                // [`Landing::settle_asked`] says so.
                Some(&record) if state.state != CopyState::ForgetAsked => {
                    let key = RowKey::new(kinds::TABLE_MESSAGE_STATE, key);
                    self.put_state(key, &row, &MessageStateRow { record, ..state });
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// The service deleted a message whose copy the vault keeps: the copy's state row says so in this commit, as
    /// a change another pack can hear. Mail owns this fact and judges nothing from it. With
    /// `mail.copy.forget_when_service_deletes` on, and no other occurrence the service still holds pointing to
    /// the same record, the pack also asks the core to delete the copy ([`Landing::forget`]).
    fn deleted_at_service(&mut self, id: &str) -> Result<(), Refusal> {
        let fence = by_service_id(self.account, id);
        let Some(stored) = self.view.get(&fence).filter(|_| !self.gone.contains(&fence)) else { return Ok(()) };
        let Some(mut state) = stored.read::<MessageStateRow>().filter(|state| state.state == CopyState::Present) else { return Ok(()) };
        state.state = CopyState::DeletedAtService;
        if self.body.setting(self.cx, &keys::COPY_FORGET_WHEN_SERVICE_DELETES).as_bool() == Some(true) && !self.shared(&fence, state.record) {
            state.state = self.forget(state.record, stored.place)?;
        }
        state.learned = self.cx.at;
        self.put_state(fence.clone(), &stored, &state);
        self.gone.insert(fence);
        Ok(())
    }

    /// True when another occurrence the service still holds points to the same record: a row of the view that is
    /// present and that this step did not label, or a row this step landed.
    fn shared(&self, fence: &RowKey, record: Id) -> bool {
        let live = |(key, row): (Vec<u8>, Row)| key != fence.key && !self.gone.iter().any(|gone| gone.key == key) && row.read::<MessageStateRow>().is_some_and(|other| other.record == record && other.state == CopyState::Present);
        self.view.scan(&kinds::TABLE_MESSAGE_STATE, &self.occurrences()).into_iter().any(live) || self.written.iter().any(|(key, landed)| *landed == record && key != fence && key.key.starts_with(&self.occurrences()))
    }

    /// Asks the core to delete a copy's record, by Memory's own verb as an act of its own: done at once it is
    /// "forgotten"; held for the Owner's word (a delete is one-way) the copy stays, labelled "asked", and the job
    /// does not wait for him. That act commits apart from this step's batch, so the rule is: the state row
    /// follows the record. A record that is already gone (the delete landed and the step's commit did not) is
    /// "forgotten" with no second delete, and [`Landing::settle_asked`] does the same for a delete that was held.
    fn forget(&self, record: Id, place: Place) -> Result<CopyState, Refusal> {
        if self.record_gone(record) {
            return Ok(CopyState::Forgotten);
        }
        let args = postcard::to_allocvec(&record_key(RecordId(record))).expect("a row's key encodes: plain data");
        match self.core.call_verb(&powers::DELETE, &ActInput { place: Some(place), args, ..ActInput::default() }.encode()) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(CopyState::Forgotten),
            InnerCall::Held(_) => Ok(CopyState::ForgetAsked),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }

    /// The copies whose delete was asked for and has happened since (the Owner gave his word): "forgotten" now.
    fn settle_asked(&mut self) {
        for (key, row) in self.view.scan(&kinds::TABLE_MESSAGE_STATE, &self.occurrences()) {
            let Some(state) = row.read::<MessageStateRow>().filter(|state| state.state == CopyState::ForgetAsked) else { continue };
            if self.record_gone(state.record) {
                self.put_state(RowKey::new(kinds::TABLE_MESSAGE_STATE, key), &row, &MessageStateRow { state: CopyState::Forgotten, learned: self.cx.at, ..state });
            }
        }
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
    // One attachment a line: where it is in the message, its name, type and length, a tab apart. No bytes. A
    // control character of the name or the type is written as a space, so that neither ends a field or a line
    // (`read::attachments_of` reads these lines).
    let plain = |text: &str| text.replace(char::is_control, " ");
    set("attachments", message.attachments.iter().map(|a| format!("{}\t{}\t{}\t{}", a.part_id, plain(&a.name), plain(&a.content_type), a.len)).collect::<Vec<_>>().join("\n"));
    fields
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::decls::grant::Holder;

    /// The contract's function over a context with this actor, as the pack's body asks it.
    fn own_act(actor: Holder) -> bool {
        let at = Moment(1);
        let scope = core_pack_api::rows::scope::ScopeValue::nothing(actor.id, at);
        ActContext { actor, for_whom: actor, place: Place::whole_world(actor.id), settings: Default::default(), at, act: actor.id, scope }.is_own_act_of(&crate::PACK)
    }

    /// The value function alone, not the door through the Gate: only the holder of this pack's own Grant makes the
    /// pack's own act. A machine that holds the power `mail.fetch` and a person call by hand: such a call reaches
    /// the accounts of the call's place alone, and a record it is not shown is not "gone".
    #[test]
    fn own_act_is_true_of_this_packs_own_holder_alone() {
        let id = Id::of(purposes::CONTENT, &[b"an actor"]);
        assert!(own_act(core_pack_api::decls::grant::pack_holder(&crate::PACK)), "the pack's job is the pack's own act");
        assert!(!own_act(Holder::machine(id)), "a machine's call is a call by hand");
        assert!(!own_act(Holder::person(id)), "a person's call is a call by hand");
    }
}
