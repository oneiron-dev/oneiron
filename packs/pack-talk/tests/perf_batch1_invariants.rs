//! Performance & invariant regression suite for Wave 2 `pack-talk` batch 1 (`0001`-`0004`):
//! - `Served` band-floor tracking and `house_access` empty-read gating without re-decoding pages
//! - Indexed O(1) fast path for stream hand-overs, selective `ReadNeeds`, and batched `STREAM_PART` scans
//! - Single-eval `talk.wake.take` with historical `talk.wake.slot`, direct `walk_for_wake`, and Owner precedence
//! - Paginated `READ_REPLIES` / `READ_TURN_MODELS`, streaming `READ_THREAD`, and O(1)-decode `thread_tip`

mod laboratory;

use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN, TurnBody};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::ScopeValue;
use core_pack_api::rows::store::{ReaderRule, RowIndex};
use laboratory::*;
use pack_talk::forms::*;
use pack_talk::kept_forms::{conversation_row_key, turn_row_key};
use pack_talk::placed::{
    Action, Claim, Finish, GuardedWake, Outcome, Win, encode_read_args, encode_take_args,
};
use pack_talk::room_pages::PageRefused;
use pack_talk::{keys, kinds, powers, verbs, words};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

#[derive(Default, Debug, Clone)]
struct ViewCounts {
    gets: BTreeMap<Name, usize>,
    scans: BTreeMap<Name, usize>,
    message_rows: usize,
    scan_ranges: BTreeMap<Name, usize>,
    indexed: BTreeMap<Name, usize>,
    indexed_ranges: BTreeMap<Name, usize>,
    indexed_entries: BTreeMap<Name, usize>,
}

impl ViewCounts {
    fn gets(&self, table: &Name) -> usize {
        self.gets.get(table).copied().unwrap_or(0)
    }

    fn scans(&self, table: &Name) -> usize {
        self.scans.get(table).copied().unwrap_or(0)
    }

    fn scan_ranges(&self, table: &Name) -> usize {
        self.scan_ranges.get(table).copied().unwrap_or(0)
    }

    fn entity_reads(&self) -> usize {
        self.gets(&TABLE_ENTITY)
            + self.scans(&TABLE_ENTITY)
            + self.scan_ranges(&TABLE_ENTITY)
            + self.indexed.get(&TABLE_ENTITY).copied().unwrap_or(0)
            + self.indexed_ranges.values().sum::<usize>()
            + self
                .indexed_entries
                .get(&TABLE_ENTITY)
                .copied()
                .unwrap_or(0)
    }
}

struct CountingView<'a> {
    inner: &'a dyn View,
    counts: Arc<Mutex<ViewCounts>>,
}

impl<'a> CountingView<'a> {
    fn new(inner: &'a dyn View, counts: Arc<Mutex<ViewCounts>>) -> Self {
        Self { inner, counts }
    }
}

impl View for CountingView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        *self
            .counts
            .lock()
            .unwrap()
            .gets
            .entry(key.table.clone())
            .or_insert(0) += 1;
        self.inner.get(key)
    }

    fn get_for_display(&self, key: &RowKey) -> Option<Row> {
        *self
            .counts
            .lock()
            .unwrap()
            .gets
            .entry(key.table.clone())
            .or_insert(0) += 1;
        self.inner.get_for_display(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let rows = self.inner.scan(table, prefix);
        let mut counts = self.counts.lock().unwrap();
        *counts.scans.entry(table.clone()).or_default() += 1;
        if *table == TABLE_MESSAGE {
            counts.message_rows += rows.len();
        }
        rows
    }

    fn scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        *self
            .counts
            .lock()
            .unwrap()
            .scan_ranges
            .entry(table.clone())
            .or_insert(0) += 1;
        self.inner.scan_range(table, from, to, limit)
    }

    fn seq(&self) -> u64 {
        self.inner.seq()
    }

    fn fault(&self) -> Option<Refusal> {
        self.inner.fault()
    }

    fn callers_value(&self, key: &RowKey) -> Option<ScopeValue> {
        self.inner.callers_value(key)
    }

    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        self.inner.kind_of(kind)
    }

    fn kept(&self, what: &[u8]) -> Option<Vec<u8>> {
        self.inner.kept(what)
    }

    fn keep(&self, what: &[u8], sum: &[u8]) {
        self.inner.keep(what, sum);
    }

    fn kept_from(&self, what: &[u8], tables: &[Name]) -> Option<Vec<u8>> {
        self.inner.kept_from(what, tables)
    }

    fn keep_from(&self, what: &[u8], tables: &[Name], value: &[u8]) {
        self.inner.keep_from(what, tables, value);
    }

    fn indexed(&self, index: &RowIndex, key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        *self
            .counts
            .lock()
            .unwrap()
            .indexed
            .entry(index.table.clone())
            .or_insert(0) += 1;
        self.inner.indexed(index, key)
    }

    fn indexed_range(
        &self,
        index: &Name,
        lo: &[u8],
        hi: Option<&[u8]>,
        limit: usize,
        newest: bool,
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        *self
            .counts
            .lock()
            .unwrap()
            .indexed_ranges
            .entry(index.clone())
            .or_insert(0) += 1;
        self.inner.indexed_range(index, lo, hi, limit, newest)
    }

    fn indexed_entries(
        &self,
        index: &RowIndex,
        from: (&[u8], &[u8]),
        to: Option<&[u8]>,
        limit: usize,
    ) -> Option<Vec<(Vec<u8>, Vec<u8>, Row)>> {
        *self
            .counts
            .lock()
            .unwrap()
            .indexed_entries
            .entry(index.table.clone())
            .or_insert(0) += 1;
        self.inner.indexed_entries(index, from, to, limit)
    }
}

fn measure_next(lab: &Lab, verb: Name) -> Arc<Mutex<ViewCounts>> {
    let counts = Arc::new(Mutex::new(ViewCounts::default()));
    let c = counts.clone();
    lab.steps.next(verb, move |call| {
        let counting = CountingView::new(call.view, c);
        call.answer_over(&counting)
    });
    counts
}

fn reply_placing(room: Id, thread: Id, follows: Id) -> TurnPlacing {
    TurnPlacing {
        thread: Some(thread),
        ..placing(room, Some(follows))
    }
}

fn stored_turn_level(lab: &mut Lab, turn_id: Id) -> u8 {
    let key = turn_row_key(lab.room.id, turn_id);
    let rows = lab.rows(&kinds::TURN);
    let row = rows.get(&key).expect("stored turn row");
    row.read_in_form::<TurnBody>().expect("turn body").level
}

fn test_win(name: &str) -> Win {
    let [order, key, machine, generation, session] =
        ["order", "key", "machine", "generation", "session"].map(|of| id(&format!("{name} {of}")));
    Win {
        order,
        key,
        machine,
        generation,
        session,
    }
}

#[test]
fn stream_finish_uses_indexed_fast_path_and_batch_part_scan() {
    let mut lab = Lab::open();
    let room = lab.room.id;

    // Populate 40 prior trunk turns in an indexed room.
    let mut last_prior = None;
    for i in 0..40 {
        lab.vault.machine.later(1_000);
        let posted = lab.post(None, lab.to(&[]), &format!("prior turn {i}"));
        last_prior = Some(posted.turn);
    }
    let last_prior = last_prior.expect("prior turns");

    // Begin a plain stream and append 12 parts.
    let begun: StreamSeen = lab.done(
        None,
        verbs::STREAM_BEGIN,
        &StreamBeginArgs {
            placing: placing(room, None),
            quote: None,
        },
    );
    let mut expected_text = String::new();
    for i in 0..12 {
        let piece = format!("part-{i:02} ");
        expected_text.push_str(&piece);
        let _: StreamSeen = lab.done(
            None,
            verbs::STREAM_APPEND,
            &StreamAppendArgs {
                stream: begun.stream,
                text: piece,
            },
        );
    }

    // Finish the stream while counting View ops.
    let counts = measure_next(&lab, verbs::STREAM_FINISH);
    let ended: StreamEnded = lab.done(
        None,
        verbs::STREAM_FINISH,
        &StreamEndArgs {
            stream: begun.stream,
        },
    );
    let c = counts.lock().unwrap().clone();

    let posted = ended.posted.expect("stream posted a turn");
    let read = lab
        .read_turn(None, posted.turn)
        .turn
        .expect("turn readable");
    assert_eq!(read.end, End::Complete);
    assert_eq!(read.row.follows, Some(last_prior));
    let got_text: String = read
        .messages
        .iter()
        .filter_map(|m| m.text.as_deref())
        .collect();
    assert_eq!(got_text, expected_text);

    // Indexed fast path: zero full-room TABLE_TURN scans, O(1) turn gets vs 40 prior turns.
    assert_eq!(
        c.scans(&TABLE_TURN),
        0,
        "must not scan full TABLE_TURN: {c:?}"
    );
    assert!(
        c.gets(&TABLE_TURN) <= 8,
        "expected O(1) TABLE_TURN gets vs 40 prior turns, got {}: {c:?}",
        c.gets(&TABLE_TURN)
    );
    // Selective ReadNeeds: plain stream finish does not scan TABLE_MESSAGE or read TURN_TAIL.
    assert_eq!(
        c.scans(&TABLE_MESSAGE),
        0,
        "unexpected TABLE_MESSAGE scan: {c:?}"
    );
    assert_eq!(
        c.gets(&kinds::TURN_TAIL),
        0,
        "unexpected TURN_TAIL get: {c:?}"
    );
    // Batched stream part scan: 1 scan(&STREAM_PART) instead of 12 per-part gets.
    assert_eq!(
        c.gets(&kinds::STREAM_PART),
        0,
        "must not point-get STREAM_PART: {c:?}"
    );
    assert_eq!(
        c.scans(&kinds::STREAM_PART),
        1,
        "expected single STREAM_PART scan: {c:?}"
    );

    // Also verify a framed multi-segment stream finishes via indexed fast path + batch part scan.
    let framed: StreamSeen = lab.done(
        None,
        verbs::STREAM_BEGIN,
        &StreamBeginArgs {
            placing: placing(room, None),
            quote: None,
        },
    );
    for seq in 0u32..4 {
        let _: StreamProgress = lab.done(
            None,
            verbs::STREAM_APPEND,
            &StreamAppendInput {
                stream: framed.stream,
                text: format!("segment-{seq}"),
                frame: Some(StreamFrame {
                    sequence: seq,
                    view_fragment: String::new(),
                    end: true,
                }),
            },
        );
    }
    let framed_counts = measure_next(&lab, verbs::STREAM_FINISH);
    let framed_ended: StreamEnded = lab.done(
        None,
        verbs::STREAM_FINISH,
        &StreamEndArgs {
            stream: framed.stream,
        },
    );
    let fc = framed_counts.lock().unwrap().clone();
    let framed_posted = framed_ended.posted.expect("framed stream posted");
    let framed_read = lab
        .read_turn(None, framed_posted.turn)
        .turn
        .expect("framed turn readable");
    let segs: Vec<&str> = framed_read
        .messages
        .iter()
        .filter_map(|m| m.text.as_deref())
        .collect();
    assert_eq!(
        segs,
        vec!["segment-0", "segment-1", "segment-2", "segment-3"]
    );
    assert_eq!(
        fc.scans(&TABLE_TURN),
        0,
        "framed finish scanned full TABLE_TURN: {fc:?}"
    );
    assert_eq!(
        fc.gets(&kinds::STREAM_PART),
        0,
        "framed finish point-got STREAM_PART: {fc:?}"
    );
    assert_eq!(
        fc.scans(&kinds::STREAM_PART),
        1,
        "framed finish expected 1 STREAM_PART scan: {fc:?}"
    );
}

#[test]
fn wake_take_evaluates_once_and_preserves_owner_precedence() {
    let mut lab = Lab::open();
    lab.vault.machine.at(1_000_000);
    let lead = lab.lead("lead");
    let peer = lab.person("peer");
    let carrier = lab.carrier("carrier");
    let by = Some(carrier.key);

    lab.enrol(60, 100);
    lab.say_wakes(None, "resumed");

    // Bind placement, run one guarded Claim + Finish so a historical `talk.wake.slot` row exists.
    let world_hex = lab.room.place.world.to_hex();
    let entry = json!({
        "room": lab.room.id,
        "lead": lead.person,
        "carrier": carrier.person,
        "workload": id("perf-workload"),
        "authority": id("perf-authority"),
    });
    lab.set(keys::WAKE_PLACEMENT, json!({ (world_hex): entry }));
    lab.post(Some(peer.key), lab.to(&[]), "seed wake");

    let read_args = encode_read_args(&lab.wake_args(lead.person.0));
    let guarded: GuardedWake = decode(
        &done(
            lab.call_raw(lab.room.place, by, verbs::WAKE_READ, read_args),
            &verbs::WAKE_READ,
        )
        .0,
    );
    assert!(guarded.admitted);
    let clock = guarded.line.clock.as_ref().expect("resumed clock");
    let win = test_win("first");
    let claim = Claim {
        place: lab.room.place,
        prior: guarded.line.takes,
        token: clock.due_token.clone().expect("due token"),
        entry: None,
        control: clock.stop_revision.clone(),
        revision: guarded.revision,
        win,
    };
    let claim_bytes = encode_take_args(&lab.wake_args(lead.person.0), &Action::Claim(claim));
    let _: GuardedWake = decode(
        &done(
            lab.call_raw(lab.room.place, by, verbs::WAKE_TAKE, claim_bytes),
            &verbs::WAKE_TAKE,
        )
        .0,
    );
    let finish = Finish {
        win,
        outcome: Outcome::Ended {
            started_ms: 1_000_000,
            ended_ms: 1_001_000,
            empty_tree: true,
            complete: true,
            turn: None,
            repo: None,
        },
    };
    let finish_bytes = encode_take_args(&lab.wake_args(lead.person.0), &Action::Finish(finish));
    let _: GuardedWake = decode(
        &done(
            lab.call_raw(lab.room.place, by, verbs::WAKE_TAKE, finish_bytes),
            &verbs::WAKE_TAKE,
        )
        .0,
    );
    assert_eq!(lab.rows(&kinds::WAKE_SLOT).len(), 1);

    // Unbind placement so plain `talk.wake.take` runs against the existing historical slot row.
    lab.set(keys::WAKE_PLACEMENT, json!({}));

    // While within `gap_s`, fenced plain_take fails in O(1) without scanning room turns.
    let fenced_counts = measure_next(&lab, verbs::WAKE_TAKE);
    assert_eq!(
        lab.refused(by, verbs::WAKE_TAKE, &lab.wake_args(lead.person.0)),
        words::SHAPE_REFUSED
    );
    let fc = fenced_counts.lock().unwrap().clone();
    assert_eq!(
        fc.gets(&TABLE_TURN),
        0,
        "fenced take must not read turns: {fc:?}"
    );
    assert_eq!(
        fc.scans(&TABLE_TURN),
        0,
        "fenced take must not scan turns: {fc:?}"
    );

    // Advance past `gap_s` and post peer + Owner + peer turns.
    lab.vault.machine.later(120_000);
    let peer_first = lab.post(Some(peer.key), lab.to(&[]), "peer first").turn;
    lab.vault.machine.later(1_000);
    let owner_turn = lab.post(None, lab.to(&[]), "owner speaks").turn;
    lab.vault.machine.later(1_000);
    let peer_second = lab.post(Some(peer.key), lab.to(&[]), "peer second").turn;

    // Baseline WAKE_READ vs plain WAKE_TAKE with existing slot: single evaluation & identical `rows`.
    let read_counts = measure_next(&lab, verbs::WAKE_READ);
    let read_line = lab.wake(by, lead.person.0);
    let rc = read_counts.lock().unwrap().clone();

    let take_counts = measure_next(&lab, verbs::WAKE_TAKE);
    let taken_line = lab.take(by, lead.person.0);
    let tc = take_counts.lock().unwrap().clone();

    assert!(taken_line.taken);
    assert_eq!(taken_line.line, "taken: the Owner's words in the room");
    assert_eq!(
        taken_line.rows, read_line.rows,
        "threaded effective_control must preserve exact WakeLine::rows"
    );
    assert_eq!(
        tc.entity_reads(),
        rc.entity_reads(),
        "plain_take with historical slot must evaluate control once (take={tc:?}, read={rc:?})"
    );
    // Direct walk_for_wake + OwnerWordsJudge 1-row RELAY_EVIDENCE room probe.
    assert_eq!(
        tc.scans(&TABLE_TURN),
        0,
        "must stream via index, not full TABLE_TURN scan: {tc:?}"
    );
    assert_eq!(
        tc.gets(&kinds::RELAY_EVIDENCE),
        0,
        "non-relayed room must not issue per-turn RELAY_EVIDENCE gets: {tc:?}"
    );
    assert!(
        tc.scan_ranges(&kinds::RELAY_EVIDENCE) <= 1,
        "expected at most 1 RELAY_EVIDENCE room probe: {tc:?}"
    );

    // Owner's turn comes first in WakeMark::took, ahead of peer turns.
    let mark: WakeMark = lab.rows(&kinds::WAKE_MARK)[&mark_key(lab.room.id, Some(lead.person.0))]
        .read()
        .unwrap();
    assert_eq!(mark.took, vec![owner_turn, peer_first, peer_second]);
}

#[test]
fn replies_turn_models_and_thread_tip_paginate_without_full_thread_decode() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let peer = lab.person("peer");

    let anchor = lab.post(None, lab.to(&[]), "thread anchor").turn;
    lab.vault.machine.later(1_000);
    // Advance trunk head past anchor so anchor is neither head nor newest.
    // `later_trunk` follows `anchor` on the trunk (so it is the first child in READ_REPLIES,
    // while NOT part of `thread = Some(anchor)` in READ_THREAD / READ_TURN_MODELS).
    let later_trunk = lab.post(None, lab.to(&[]), "later trunk").turn;

    // Post 25 replies all directly following `anchor` inside `thread = Some(anchor)`.
    let mut reply_ids = Vec::new();
    let mut last_reply_at = Moment(0);
    for i in 0..25 {
        lab.vault.machine.later(1_000);
        let who = if i == 0 { Some(peer.key) } else { None };
        let posted = lab.post(
            who,
            reply_placing(room, anchor, anchor),
            &format!("reply-{i:02}"),
        );
        reply_ids.push(posted.turn);
        last_reply_at = Moment(lab.vault.now());
    }
    let mut all_children = vec![later_trunk];
    all_children.extend_from_slice(&reply_ids);

    // 1. READ_REPLIES paginated in O(page) without decoding all 26 children of `anchor`.
    let rep1_counts = measure_next(&lab, verbs::READ_REPLIES);
    let rep1: RepliesPage = lab.done(
        None,
        verbs::READ_REPLIES,
        &ReadRepliesArgs {
            room,
            turn: anchor,
            after: None,
            rows: Some(3),
        },
    );
    let rep1_c = rep1_counts.lock().unwrap().clone();
    assert_eq!(
        rep1.replies.iter().map(|t| t.turn).collect::<Vec<_>>(),
        all_children[0..3]
    );
    assert_eq!(rep1.next_after, Some(all_children[2]));
    assert_eq!(rep1_c.scans(&TABLE_TURN), 0);
    assert!(
        rep1_c.gets(&TABLE_TURN) <= 8,
        "READ_REPLIES must decode O(page) turns, got {}: {rep1_c:?}",
        rep1_c.gets(&TABLE_TURN)
    );
    assert!(
        rep1_c.scans(&TABLE_MESSAGE) <= 3,
        "READ_REPLIES must scan messages only for page turns: {rep1_c:?}"
    );

    let rep2_counts = measure_next(&lab, verbs::READ_REPLIES);
    let rep2: RepliesPage = lab.done(
        None,
        verbs::READ_REPLIES,
        &ReadRepliesArgs {
            room,
            turn: anchor,
            after: rep1.next_after,
            rows: Some(3),
        },
    );
    let rep2_c = rep2_counts.lock().unwrap().clone();
    assert_eq!(
        rep2.replies.iter().map(|t| t.turn).collect::<Vec<_>>(),
        all_children[3..6]
    );
    assert_eq!(rep2.next_after, Some(all_children[5]));
    assert!(
        rep2_c.gets(&TABLE_TURN) <= 8,
        "paged READ_REPLIES must stay O(page), got {}: {rep2_c:?}",
        rep2_c.gets(&TABLE_TURN)
    );

    // 2. READ_TURN_MODELS paginated in O(page) with zero TABLE_MESSAGE scans.
    lab.set(keys::READ_TURN_MODELS_MAX, json!(3));
    let tm1_counts = measure_next(&lab, verbs::READ_TURN_MODELS);
    let tm1: TurnModels = lab.done(
        None,
        verbs::READ_TURN_MODELS,
        &ReadTurnModelsArgs {
            room,
            thread: Some(anchor),
            after: None,
        },
    );
    let tm1_c = tm1_counts.lock().unwrap().clone();
    assert_eq!(
        tm1.turns.iter().map(|t| t.turn).collect::<Vec<_>>(),
        reply_ids[0..3]
    );
    assert_eq!(tm1.next_after, Some(reply_ids[2]));
    assert_eq!(tm1_c.scans(&TABLE_MESSAGE), 0);
    assert!(
        tm1_c.gets(&TABLE_TURN) <= 8,
        "READ_TURN_MODELS must stay O(page), got {}: {tm1_c:?}",
        tm1_c.gets(&TABLE_TURN)
    );

    let tm2: TurnModels = lab.done(
        None,
        verbs::READ_TURN_MODELS,
        &ReadTurnModelsArgs {
            room,
            thread: Some(anchor),
            after: tm1.next_after,
        },
    );
    assert_eq!(
        tm2.turns.iter().map(|t| t.turn).collect::<Vec<_>>(),
        reply_ids[3..6]
    );
    assert_eq!(tm2.next_after, Some(reply_ids[5]));

    // 3. READ_THREAD streams exact count/last_at while only loading messages for the 3 page turns.
    let th1_counts = measure_next(&lab, verbs::READ_THREAD);
    let th1: ThreadPage = lab.done(
        None,
        verbs::READ_THREAD,
        &ReadThreadArgs {
            room,
            thread: anchor,
            after: None,
            rows: Some(3),
        },
    );
    let th1_c = th1_counts.lock().unwrap().clone();
    assert_eq!(
        th1.turns.iter().map(|t| t.turn).collect::<Vec<_>>(),
        reply_ids[0..3]
    );
    assert_eq!(th1.next_after, Some(reply_ids[2]));
    assert_eq!(th1.count, 25);
    assert_eq!(th1.last_at, Some(last_reply_at));
    assert!(th1.live);
    assert_eq!(th1_c.scans(&TABLE_TURN), 0);
    assert!(
        th1_c.scans(&TABLE_MESSAGE) <= 3,
        "READ_THREAD must scan messages only for page turns, got {}: {th1_c:?}",
        th1_c.scans(&TABLE_MESSAGE)
    );

    let th2: ThreadPage = lab.done(
        None,
        verbs::READ_THREAD,
        &ReadThreadArgs {
            room,
            thread: anchor,
            after: th1.next_after,
            rows: Some(3),
        },
    );
    assert_eq!(
        th2.turns.iter().map(|t| t.turn).collect::<Vec<_>>(),
        reply_ids[3..6]
    );
    assert_eq!(th2.count, 25);
    assert_eq!(th2.last_at, Some(last_reply_at));

    // 4. TURN_ASK_AGAIN on reply_ids[0] uses O(1)-decode `thread_tip` -> follows reply_ids[24].
    let ask_counts = measure_next(&lab, verbs::TURN_ASK_AGAIN);
    let retried: Posted = lab.done(
        None,
        verbs::TURN_ASK_AGAIN,
        &AskAgainArgs {
            room,
            ask: AskAgain {
                turn: reply_ids[0],
                how: AskHow::MakeAgain,
            },
        },
    );
    let ask_c = ask_counts.lock().unwrap().clone();
    let retried_turn = lab
        .read_turn(None, retried.turn)
        .turn
        .expect("retried turn");
    assert_eq!(retried_turn.row.thread, Some(anchor));
    assert_eq!(retried_turn.row.follows, Some(reply_ids[24]));
    assert_eq!(
        ask_c.scans(&TABLE_TURN),
        0,
        "ask_again scanned full TABLE_TURN: {ask_c:?}"
    );
    assert!(
        ask_c.gets(&TABLE_TURN) <= 14,
        "thread_tip must decode O(1) turns vs 25 replies, got {}: {ask_c:?}",
        ask_c.gets(&TABLE_TURN)
    );
    assert!(
        ask_c.scans(&TABLE_MESSAGE) <= 2,
        "ask_again must load messages only for target turn, got {}: {ask_c:?}",
        ask_c.scans(&TABLE_MESSAGE)
    );
}

#[test]
fn newest_first_opens_the_last_40_of_300_in_one_read() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let thread = lab.post(None, lab.to(&[]), "root").turn;
    let mut ids = vec![thread];
    for _ in 0..300 {
        let reply = reply_placing(room, thread, thread);
        ids.push(lab.post(None, reply, "reply").turn);
    }
    ids.reverse();

    let mut request = ReadThreadInput::newest_first(room, thread, 40);
    assert_eq!(
        request,
        of_json::<ReadThreadInput>(json!({
            "room": room, "thread": thread, "rows": 40, "order": "NewestFirst"
        }))
    );
    let counts = measure_next(&lab, verbs::READ_THREAD);
    let mut page: ThreadPage = lab.done(None, verbs::READ_THREAD, &request);
    let turns = |page: &ThreadPage| page.turns.iter().map(|t| t.turn).collect::<Vec<_>>();
    assert_eq!(turns(&page), ids[..40]);
    assert_eq!(page.count, 301);
    assert_eq!(page.next_after, Some(ids[39]));
    let counts = counts.lock().unwrap().clone();
    assert_eq!(counts.scans(&TABLE_TURN), 0);
    assert_eq!(counts.message_rows, 40);

    // The total grows, but the next page still starts just behind the same turn.
    lab.post(None, reply_placing(room, thread, thread), "newer");
    for older in ids[40..].chunks(40) {
        request = request.next_page(&page).expect("older turns remain");
        page = lab.done(None, verbs::READ_THREAD, &request);
        assert_eq!(turns(&page), older);
        assert_eq!(page.count, 302);
        assert_eq!(
            page.next_after,
            older.last().copied().filter(|&id| id != thread)
        );
    }
    assert!(request.next_page(&page).is_none());
}

/// A page of the main line's turn models reads each turn of the trunk once and nothing else of the room: no turn of a
/// thread or of a fork, no message, no scan. A room with no turn reads none, under the first marker of its index alone.
/// A cursor that names no turn of the line is refused.
#[test]
fn main_line_turn_models_reads_trunk_without_room_or_message_scans() {
    let mut lab = Lab::open();
    let full = lab.room;
    let trunk: Vec<Id> = (0..5)
        .map(|i| lab.post(None, lab.to(&[]), &format!("trunk {i}")).turn)
        .collect();
    // Off the line, under the four turns below the head.
    let below = |i: usize| trunk[i % 4];
    let replies: Vec<Id> = (0..40)
        .map(|i| {
            let reply = reply_placing(full.id, below(i), below(i));
            lab.post(None, reply, "in a thread").turn
        })
        .collect();
    let forks: Vec<Id> = (0..15)
        .map(|i| {
            let fork = placing(full.id, Some(below(i)));
            lab.post(None, fork, "a fork").turn
        })
        .collect();

    // The turns a page tells, where the next one starts, and how many turns the call read.
    let read = |lab: &mut Lab, after: Option<Id>| {
        let counts = measure_next(lab, verbs::READ_TURN_MODELS);
        let args = ReadTurnModelsArgs {
            room: lab.room.id,
            thread: None,
            after,
        };
        let page: TurnModels = lab.done(None, verbs::READ_TURN_MODELS, &args);
        let c = counts.lock().unwrap().clone();
        for table in [&TABLE_TURN, &TABLE_MESSAGE] {
            assert_eq!(c.scans(table) + c.scan_ranges(table), 0, "{table}: {c:?}");
        }
        assert_eq!(c.gets(&TABLE_MESSAGE), 0, "{c:?}");
        let turns: Vec<Id> = page.turns.iter().map(|t| t.turn).collect();
        (turns, page.next_after, c.gets(&TABLE_TURN))
    };
    lab.set(keys::READ_TURN_MODELS_MAX, json!(3));
    let mut after = None;
    for (line, next) in [(&trunk[..3], Some(trunk[2])), (&trunk[3..], None)] {
        let (turns, next_after, gets) = read(&mut lab, after);
        assert_eq!((turns.as_slice(), next_after), (line, next));
        assert!(
            gets <= trunk.len(),
            "{gets} turns read for a trunk of 5 in a room of 60"
        );
        after = next_after;
    }

    let empty = lab.make_room(inside(world("home"), "empty"));
    lab.enter(empty);
    let marker = [conversation_row_key(empty.id).key.as_slice(), b"/index"].concat();
    lab.plant(vec![Draft::new(
        RowKey::new(kinds::ROOM_INDEX, marker),
        kinds::ROOM_INDEX,
        empty.place,
        Vec::from(*b"indexed"),
    )]);
    assert_eq!(read(&mut lab, None), (Vec::new(), None, 0));

    for (room, after) in [(full, replies[0]), (full, forks[0]), (empty, trunk[0])] {
        lab.enter(room);
        let args = ReadTurnModelsArgs {
            room: room.id,
            thread: None,
            after: Some(after),
        };
        let refusal = proofs_host::refused(lab.call(None, verbs::READ_TURN_MODELS, &args));
        assert_eq!(
            (refusal.word, refusal.why.as_str()),
            (words::PAGE_REFUSED, PageRefused::CursorNotInList.reason())
        );
    }
}

#[test]
fn served_band_floor_tracks_all_write_verbs_and_house_access_keeps_empty_check() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let lead = lab.lead("lead");

    // Seed a RESTRICTED turn so every subsequent write reading it must stamp >= RESTRICTED.
    let secret = lab.post_with(
        Some(lead.key),
        verbs::TURN_POST,
        &restricted(lab.to(&[lab.owner]), "restricted trunk"),
    );
    assert_eq!(stored_turn_level(&mut lab, secret.turn), level::RESTRICTED);

    // 1. Plain TURN_POST stating PUBLIC still stamps RESTRICTED via Served::strictest().
    let mut public_post = turn(lab.to(&[]), "plain follow-up");
    public_post.level = Some(level::PUBLIC);
    let plain = lab.post_with(None, verbs::TURN_POST, &public_post);
    assert_eq!(stored_turn_level(&mut lab, plain.turn), level::RESTRICTED);

    // 2. STREAM_FINISH stamps RESTRICTED via tracks_strictest(STREAM_FINISH).
    let begun: StreamSeen = lab.done(
        None,
        verbs::STREAM_BEGIN,
        &StreamBeginArgs {
            placing: placing(room, None),
            quote: None,
        },
    );
    let _: StreamSeen = lab.done(
        None,
        verbs::STREAM_APPEND,
        &StreamAppendArgs {
            stream: begun.stream,
            text: "streamed follow-up".into(),
        },
    );
    let finished: StreamEnded = lab.done(
        None,
        verbs::STREAM_FINISH,
        &StreamEndArgs {
            stream: begun.stream,
        },
    );
    let stream_turn = finished.posted.expect("stream posted").turn;
    assert_eq!(stored_turn_level(&mut lab, stream_turn), level::RESTRICTED);

    // 3. TURN_ASK_AGAIN, TURN_CHOICE, and TURN_JOB_END all preserve the RESTRICTED floor.
    let asked: Posted = lab.done(
        None,
        verbs::TURN_ASK_AGAIN,
        &AskAgainArgs {
            room,
            ask: AskAgain {
                turn: secret.turn,
                how: AskHow::MakeAgain,
            },
        },
    );
    assert_eq!(stored_turn_level(&mut lab, asked.turn), level::RESTRICTED);

    let card = lab.card(lead, lab.owner, "Choose path?");
    assert_eq!(stored_turn_level(&mut lab, card.turn), level::RESTRICTED);

    let job = lab.job_end(None, "job completed");
    assert_eq!(stored_turn_level(&mut lab, job.turn), level::RESTRICTED);

    // 4. Read-only verbs run with track_strictest=false (never panic on debug_assert!).
    let page = lab.page(None);
    assert!(page.turns.len() >= 6);
    let got_turn = lab.read_turn(None, plain.turn);
    assert_eq!(got_turn.turn.as_ref().map(|t| t.turn), Some(plain.turn));

    let missing = id("unknown turn in member room");
    let empty_turn: RelayTurnRead = lab.done(
        None,
        verbs::READ_TURN,
        &ReadTurnArgs {
            room,
            turn: missing,
        },
    );
    assert!(empty_turn.turn.is_none());
    let empty_thread: ThreadPage = lab.done(
        None,
        verbs::READ_THREAD,
        &ReadThreadArgs {
            room,
            thread: missing,
            after: None,
            rows: Some(4),
        },
    );
    assert!(empty_thread.turns.is_empty());
    let empty_replies: RepliesPage = lab.done(
        None,
        verbs::READ_REPLIES,
        &ReadRepliesArgs {
            room,
            turn: missing,
            after: None,
            rows: Some(4),
        },
    );
    assert!(empty_replies.replies.is_empty());
    let empty_models: TurnModels = lab.done(
        None,
        verbs::READ_TURN_MODELS,
        &ReadTurnModelsArgs {
            room,
            thread: Some(missing),
            after: None,
        },
    );
    assert!(empty_models.turns.is_empty());
    let span: SpanRead = lab.done(
        None,
        verbs::READ_SPAN,
        &ReadSpanArgs {
            room,
            after: secret.turn,
            through: plain.turn,
            session: None,
            include_forks: false,
        },
    );
    assert_eq!(span.turns.len(), 1);

    // 5. `house_access` empty-read gating refuses an outsider on all five sub-read verbs
    //    while keeping `READ_ROOM` empty.
    let house = lab.room;
    let seat = lab.agent("house seat", &[powers::READ, powers::POST]);
    let child = lab.make_room(inside(house.place, "isolated room"));
    lab.enter(child);
    let child_turn = lab.post(None, lab.to(&[]), "private to child").turn;
    let outsider = Some(seat.key);

    assert_eq!(
        word(lab.call_at(
            child.place,
            outsider,
            verbs::READ_TURN,
            &ReadTurnArgs {
                room: child.id,
                turn: child_turn,
            },
        )),
        words::NOT_IN_ROOM
    );
    assert_eq!(
        word(lab.call_at(
            child.place,
            outsider,
            verbs::READ_THREAD,
            &ReadThreadArgs {
                room: child.id,
                thread: child_turn,
                after: None,
                rows: None,
            },
        )),
        words::NOT_IN_ROOM
    );
    assert_eq!(
        word(lab.call_at(
            child.place,
            outsider,
            verbs::READ_REPLIES,
            &ReadRepliesArgs {
                room: child.id,
                turn: child_turn,
                after: None,
                rows: None,
            },
        )),
        words::NOT_IN_ROOM
    );
    assert_eq!(
        word(lab.call_at(
            child.place,
            outsider,
            verbs::READ_SPAN,
            &ReadSpanArgs {
                room: child.id,
                after: child_turn,
                through: child_turn,
                session: None,
                include_forks: false,
            },
        )),
        words::NOT_IN_ROOM
    );
    assert_eq!(
        word(lab.call_at(
            child.place,
            outsider,
            verbs::READ_TURN_MODELS,
            &ReadTurnModelsArgs {
                room: child.id,
                thread: Some(child_turn),
                after: None,
            },
        )),
        words::NOT_IN_ROOM
    );
    let outsider_room: RoomPage = decode(
        &done(
            lab.call_at(
                child.place,
                outsider,
                verbs::READ_ROOM,
                &ReadRoomArgs {
                    room: child.id,
                    after: None,
                    rows: None,
                    order: None,
                    limit: None,
                },
            ),
            &verbs::READ_ROOM,
        )
        .0,
    );
    assert!(outsider_room.turns.is_empty());
}
