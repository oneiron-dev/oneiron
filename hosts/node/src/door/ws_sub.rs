//! Live WebSocket subscriptions in the door's main loop, with bounded debounced coalescing.
//!
//! Tracks active read subscriptions across all admitted WebSocket connections, evaluates them
//! with zero writes through [`core_gate::Gate::eval_subscription_read`], formats `sub.data` and
//! coalesced `sub.batch` replies matching `rpc.response` with the extra top-level `"commit"`
//! member, deduplicates identical re-evaluated answers, and pushes updates into each connection's
//! single ordered [`ws::Sink`].
//!
//! COALESCING & CAUSAL ORDER:
//! - Commits matching a subscription's [`ReadDeps`] mark the subscription dirty without dropping
//!   any invalidation; `*subs_seq` always advances strictly through `feed_items_since` /
//!   `feed_pruned_through`.
//! - By default each subscription coalesces rapid commit bursts over a 16 ms debounce window
//!   capped at a 50 ms maximum wait from the first dirty commit (so bursts of 10-100 rapid commits
//!   collapse into 1 evaluation & 1 push per window without starvation).
//! - Subscriptions with `coalesce_ms: 0` flush immediately on every matching commit.
//! - Causal ordering on the committing connection always holds: any dirty subscriptions owned by
//!   the committing WebSocket connection flush IMMEDIATELY before its `rpc.response` or
//!   `rpc.batch.response` leaves.
//! - Explicit barriers (`sub.flush`, `sub.open`, `sub.open_batch`, commit-quiet before background
//!   ticks, key/membership revocation, and host close) flush deterministically so no update is
//!   ever dropped or stranded.
//! - Connections that have opted into batching get bounded `sub.batch` frames. Other
//!   connections always receive individual `sub.data` answers.

use super::declared_refusal;
use crate::Host;
use crate::ws::{self, SubBatchEntry};
use core_base::register::Name;
use core_gate::call::{BoundKey, ReadDeps, SubscriptionEval};
use core_rows::scope::Place;
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// What the loop's trace calls subscription lifecycle events.
pub(super) const METHOD_OPEN: &str = "sub.open";
pub(super) const METHOD_OPEN_BATCH: &str = "sub.open_batch";
pub(super) const METHOD_CLOSE: &str = "sub.close";
pub(super) const METHOD_CLOSE_BATCH: &str = "sub.close_batch";
pub(super) const METHOD_FLUSH: &str = "sub.flush";

/// Time for due reads between door requests. A single read always gets to finish.
const FLUSH_TURN_BUDGET: Duration = Duration::from_millis(15);

/// Default debounce window for subscription coalescing (~1 frame at 60 Hz).
pub(super) const DEFAULT_COALESCE_MS: u64 = 16;

/// Default maximum wait cap from the first dirty commit before forcing a flush.
pub(super) const DEFAULT_MAX_WAIT_MS: u64 = 50;

/// Upper bound on client-requested debounce window (prevents unbounded staleness/buffering).
pub(super) const MAX_COALESCE_MS: u64 = 5_000;

/// Upper bound on client-requested max-wait cap.
pub(super) const MAX_MAX_WAIT_MS: u64 = 10_000;

/// Maximum subscriptions accepted in one `sub.open_batch` frame.
pub(super) const MAX_SUB_BATCH_ITEMS: usize = 64;

/// Maximum payload bytes accepted in one `sub.open_batch` frame.
pub(super) const MAX_SUB_BATCH_BYTES: usize = 1 << 20;

/// Opaque per-host identifier for one admitted WebSocket connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct ConnId(pub(super) u64);

/// JSON-RPC error tuple matching `ws_rpc::NotDone`.
pub(super) type NotDone = (i64, String, Option<Value>);

/// Bounded debounced coalescing policy for a single live subscription.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CoalescePolicy {
    pub(super) debounce: Duration,
    pub(super) max_wait: Duration,
    // The default debounce is not evidence that the caller understands sub.batch.
    batch_opt_in: bool,
}

impl Default for CoalescePolicy {
    fn default() -> Self {
        Self {
            debounce: Duration::from_millis(DEFAULT_COALESCE_MS),
            max_wait: Duration::from_millis(DEFAULT_MAX_WAIT_MS),
            batch_opt_in: false,
        }
    }
}

impl CoalescePolicy {
    /// Immediate / zero-debounce mode (`coalesce_ms: 0`) for latency-critical subscriptions.
    pub(super) const fn immediate() -> Self {
        Self {
            debounce: Duration::ZERO,
            max_wait: Duration::ZERO,
            batch_opt_in: false,
        }
    }

    pub(super) fn is_immediate(&self) -> bool {
        self.debounce.is_zero()
    }

    /// Validates optional client-supplied `coalesce_ms` / `max_wait_ms` bounds.
    pub(super) fn from_options(
        coalesce_ms: Option<u64>,
        max_wait_ms: Option<u64>,
    ) -> Result<Self, NotDone> {
        if let Some(ms) = coalesce_ms
            && ms > MAX_COALESCE_MS
        {
            return Err((
                -32602,
                format!("coalesce_ms exceeds maximum ({MAX_COALESCE_MS} ms)"),
                None,
            ));
        }
        if let Some(ms) = max_wait_ms
            && ms > MAX_MAX_WAIT_MS
        {
            return Err((
                -32602,
                format!("max_wait_ms exceeds maximum ({MAX_MAX_WAIT_MS} ms)"),
                None,
            ));
        }
        if coalesce_ms == Some(0) {
            return Ok(Self::immediate());
        }
        let debounce_ms = coalesce_ms.unwrap_or(DEFAULT_COALESCE_MS);
        let cap_ms = max_wait_ms.unwrap_or(DEFAULT_MAX_WAIT_MS);
        Ok(Self {
            debounce: Duration::from_millis(debounce_ms.min(cap_ms)),
            max_wait: Duration::from_millis(cap_ms),
            batch_opt_in: coalesce_ms.is_some_and(|ms| ms > 0),
        })
    }
}

/// Dirty scheduling window for a subscription invalidated by one or more commits.
#[derive(Clone, Copy, Debug)]
struct DirtyMark {
    first_dirty: Instant,
    due_at: Instant,
}

/// Read-only coalescing counters tracked by [`SubBook`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct CoalesceStats {
    pub(super) dirty_marks: u64,
    pub(super) evaluations: u64,
    pub(super) pushes_sent: u64,
    pub(super) batch_frames_sent: u64,
    pub(super) dedup_skips: u64,
}

/// A validated `sub.open` request ready for the door's main loop.
#[derive(Clone)]
pub(super) struct SubOpen {
    pub(super) conn: ConnId,
    pub(super) id: u64,
    pub(super) generation: u64,
    pub(super) key: BoundKey,
    pub(super) verb: Name,
    pub(super) args: Vec<u8>,
    pub(super) place: Place,
    pub(super) policy: CoalescePolicy,
    pub(super) omit_raw: bool,
    pub(super) sink: ws::Sink,
}

impl SubOpen {
    pub(super) fn verb(&self) -> &Name {
        &self.verb
    }
}

/// One validated or door-rejected item inside `sub.open_batch` or inline `rpc.batch` subscriptions.
pub(super) enum SubOpenItem {
    Ready(SubOpen),
    Rejected {
        id: u64,
        generation: u64,
        error: NotDone,
    },
}

impl SubOpenItem {
    pub(super) fn id_and_gen(&self) -> (u64, u64) {
        match self {
            SubOpenItem::Ready(open) => (open.id, open.generation),
            SubOpenItem::Rejected { id, generation, .. } => (*id, *generation),
        }
    }

    pub(super) fn verb(&self) -> Option<&Name> {
        match self {
            SubOpenItem::Ready(open) => Some(&open.verb),
            SubOpenItem::Rejected { .. } => None,
        }
    }
}

/// A validated `sub.open_batch` request ready for the door's main loop.
pub(super) struct SubOpenBatch {
    pub(super) conn: ConnId,
    pub(super) sink: ws::Sink,
    pub(super) items: Vec<SubOpenItem>,
}

impl SubOpenBatch {
    pub(super) fn verbs(&self) -> String {
        super::ws_rpc::batch_verbs(self.items.iter().map(SubOpenItem::verb))
    }
}

/// A `sub.close` request handed to the door's main loop.
#[derive(Clone, Copy, Debug)]
pub(super) struct SubClose {
    pub(super) conn: ConnId,
    pub(super) id: u64,
    pub(super) generation: u64,
}

/// A `sub.close_batch` request handed to the door's main loop.
#[derive(Clone, Debug)]
pub(super) struct SubCloseBatch {
    pub(super) conn: ConnId,
    pub(super) items: Vec<(u64, u64)>,
}

/// Result of evaluating and optionally registering one subscription in a batch open.
pub(super) struct BatchSubEval {
    pub(super) id: u64,
    pub(super) generation: u64,
    pub(super) commit: u64,
    pub(super) bytes: Vec<u8>,
    pub(super) keep_open: bool,
    pub(super) disconnect: bool,
}

/// Commit-independent semantic answer used to deduplicate re-evaluated subscription results.
#[derive(Clone, Debug, PartialEq, Eq)]
enum SubBody {
    Done {
        output: Vec<u8>,
        partial: bool,
    },
    Error {
        code: i64,
        message: String,
        data: Option<Value>,
    },
}

struct LiveSub {
    generation: u64,
    key: BoundKey,
    verb: Name,
    args: Vec<u8>,
    place: Place,
    sink: ws::Sink,
    deps: ReadDeps,
    last_sent: SubBody,
    policy: CoalescePolicy,
    omit_raw: bool,
    dirty: Option<DirtyMark>,
}

/// All live WebSocket subscriptions currently registered with the serving door loop.
#[derive(Default)]
pub(super) struct SubBook {
    active: BTreeMap<(ConnId, u64), LiveSub>,
    // Avoid walking all subscriptions between every pair of lines in a read storm.
    next_due: Option<Instant>,
    stats: CoalesceStats,
}

impl SubBook {
    pub(super) fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    pub(super) fn has_dirty(&self) -> bool {
        self.next_due.is_some()
    }

    /// Time remaining until the earliest dirty subscription's debounce or max-wait deadline.
    pub(super) fn next_flush_in(&self, now: Instant) -> Option<Duration> {
        self.next_due.map(|due| due.saturating_duration_since(now))
    }

    fn refresh_deadline(&mut self) {
        self.next_due = self
            .active
            .values()
            .filter_map(|s| s.dirty.map(|m| m.due_at))
            .min();
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn stats(&self) -> CoalesceStats {
        self.stats
    }

    fn push_updates(
        &mut self,
        sink: &ws::Sink,
        entries: Vec<SubBatchEntry>,
    ) -> std::io::Result<()> {
        self.stats.pushes_sent += entries.len() as u64;
        if entries.len() > 1 && sink.accepts_sub_batch() {
            self.stats.batch_frames_sent += 1;
            return sink.push_sub_batch(entries, false);
        }
        for entry in entries {
            sink.push_sub(
                entry.id,
                entry.generation,
                entry.bytes,
                entry.keep_open,
                false,
            )?;
        }
        Ok(())
    }

    pub(super) fn remove_sub(&mut self, close: SubClose) {
        if let Some(existing) = self.active.get(&(close.conn, close.id))
            && existing.generation == close.generation
        {
            let dirty = existing.dirty.is_some();
            self.active.remove(&(close.conn, close.id));
            if dirty {
                self.refresh_deadline();
            }
        }
    }

    pub(super) fn remove_subs(&mut self, batch: SubCloseBatch) {
        for (id, generation) in batch.items {
            self.remove_sub(SubClose {
                conn: batch.conn,
                id,
                generation,
            });
        }
    }

    pub(super) fn remove_conn(&mut self, conn: ConnId) {
        self.active.retain(|(c, _), _| *c != conn);
        self.refresh_deadline();
    }
}

/// Formats one `sub.data` reply JSON object matching `rpc.response` with top-level `"commit": N`.
pub(super) fn sub_value(answered: Result<Value, NotDone>, commit: u64) -> Value {
    let mut reply = super::ws_rpc::rpc_item_value(answered);
    reply["commit"] = commit.into();
    reply
}

/// Formats one `sub.data` reply line: exact JSON-RPC 2.0 reply object matching `rpc.response`
/// with one extra top-level `"commit": N` member and a trailing LF.
pub(super) fn sub_line(answered: Result<Value, NotDone>, commit: u64) -> String {
    let mut line = sub_value(answered, commit).to_string();
    line.push('\n');
    line
}

#[derive(Clone)]
struct EvalOutcome {
    body: SubBody,
    deps: ReadDeps,
    keep_open: bool,
    disconnect: bool,
}

impl Host {
    fn eval_sub_body(
        &mut self,
        key: &BoundKey,
        verb: &Name,
        args: &[u8],
        place: Place,
    ) -> EvalOutcome {
        self.speakers_now();
        let input = self.framed(verb, args.to_vec(), place);
        let times = self.clock.now();
        match self
            .gate
            .eval_subscription_read(key, verb, input, place, times)
        {
            SubscriptionEval::Done {
                output,
                partial,
                deps,
            } => EvalOutcome {
                body: SubBody::Done { output, partial },
                deps,
                keep_open: true,
                disconnect: false,
            },
            SubscriptionEval::Refused {
                refusal,
                disconnect,
                deps,
            } => {
                let (code, message, data) = declared_refusal(&self.linked, verb, refusal, None);
                EvalOutcome {
                    body: SubBody::Error {
                        code,
                        message,
                        data,
                    },
                    deps,
                    keep_open: !disconnect,
                    disconnect,
                }
            }
            SubscriptionEval::NotSubscribable(refusal) => {
                let (code, message, data) = declared_refusal(&self.linked, verb, refusal, None);
                EvalOutcome {
                    body: SubBody::Error {
                        code,
                        message,
                        data,
                    },
                    deps: ReadDeps::default(),
                    keep_open: false,
                    disconnect: false,
                }
            }
        }
    }

    fn render_sub_body(&self, verb: &Name, body: &SubBody, commit: u64, omit_raw: bool) -> Vec<u8> {
        let answered = match body {
            SubBody::Done { output, partial } => {
                let mut map = serde_json::Map::new();
                map.insert("answer".into(), "done".into());
                map.insert(
                    "output".into(),
                    self.forms
                        .rpc_result_value(verb, output)
                        .unwrap_or(Value::Null),
                );
                if !omit_raw {
                    map.insert("output_raw".into(), core_base::hex::encode(output).into());
                }
                if *partial {
                    map.insert("partial".into(), Value::Bool(true));
                }
                map.insert("receipt".into(), Value::Null);
                Ok(Value::Object(map))
            }
            SubBody::Error {
                code,
                message,
                data,
            } => Err((*code, message.clone(), data.clone())),
        };
        sub_line(answered, commit).into_bytes()
    }

    /// Evaluates one validated subscription with zero writes and registers it in `subs` when it
    /// stays open. Shared by `sub.open`, `sub.open_batch`, and inline `rpc.batch` subscriptions.
    pub(super) fn register_sub_for_batch(
        &mut self,
        open: SubOpen,
        subs: &mut SubBook,
        commit_seq: &AtomicU64,
    ) -> BatchSubEval {
        let outcome = self.eval_sub_body(&open.key, &open.verb, &open.args, open.place);
        let commit = self.gate.seq();
        commit_seq.store(commit, Ordering::Relaxed);
        let bytes = self.render_sub_body(&open.verb, &outcome.body, commit, open.omit_raw);
        let id = open.id;
        let generation = open.generation;
        let keep_open = outcome.keep_open && !outcome.disconnect;
        if keep_open {
            subs.active.insert(
                (open.conn, open.id),
                LiveSub {
                    generation: open.generation,
                    key: open.key,
                    verb: open.verb,
                    args: open.args,
                    place: open.place,
                    sink: open.sink,
                    deps: outcome.deps,
                    last_sent: outcome.body,
                    policy: open.policy,
                    omit_raw: open.omit_raw,
                    dirty: None,
                },
            );
        }
        BatchSubEval {
            id,
            generation,
            commit,
            bytes,
            keep_open,
            disconnect: outcome.disconnect,
        }
    }

    /// Handles one `sub.open` on the door loop: flushes any dirty existing subscriptions for this
    /// connection first (preserving FIFO order), evaluates with zero writes, delivers the initial
    /// `sub.data` snapshot (or refusal), and registers the subscription if it stays open.
    pub(super) fn answer_sub_open(
        &mut self,
        open: SubOpen,
        subs: &mut SubBook,
        subs_seq: &mut u64,
        commit_seq: &AtomicU64,
    ) {
        if open.policy.batch_opt_in {
            open.sink.enable_sub_batch();
        }
        self.flush_conn_subscriptions(open.conn, subs, subs_seq, commit_seq);
        if !open.sink.is_open() {
            subs.remove_conn(open.conn);
            return;
        }
        let conn = open.conn;
        let sink = open.sink.clone();
        let eval = self.register_sub_for_batch(open, subs, commit_seq);
        if eval.disconnect {
            let _ = sink.push_sub(eval.id, eval.generation, eval.bytes, false, true);
            subs.remove_conn(conn);
            return;
        }
        if sink
            .push_sub(eval.id, eval.generation, eval.bytes, eval.keep_open, false)
            .is_err()
        {
            subs.remove_conn(conn);
        }
    }

    /// Handles one `sub.open_batch` on the door loop: flushes any dirty existing subscriptions for
    /// this connection, evaluates every subscription in order (aborting immediately on key
    /// revocation), registers live subscriptions, and queues the initial snapshots in order.
    pub(super) fn answer_sub_open_batch(
        &mut self,
        batch: SubOpenBatch,
        subs: &mut SubBook,
        subs_seq: &mut u64,
        commit_seq: &AtomicU64,
    ) {
        batch.sink.enable_sub_batch();
        self.flush_conn_subscriptions(batch.conn, subs, subs_seq, commit_seq);
        if !batch.sink.is_open() {
            subs.remove_conn(batch.conn);
            return;
        }
        let mut entries = Vec::with_capacity(batch.items.len());
        let mut disconnected = false;
        for item in batch.items {
            match item {
                SubOpenItem::Ready(open) => {
                    let eval = self.register_sub_for_batch(open, subs, commit_seq);
                    if eval.disconnect {
                        // Key revoked mid-batch: abort remaining items, evict all subscriptions of
                        // this connection, and close the connection cleanly after sending refusal.
                        let _ =
                            batch
                                .sink
                                .push_sub(eval.id, eval.generation, eval.bytes, false, true);
                        subs.remove_conn(batch.conn);
                        disconnected = true;
                        break;
                    }
                    entries.push(SubBatchEntry {
                        id: eval.id,
                        generation: eval.generation,
                        bytes: eval.bytes,
                        keep_open: eval.keep_open,
                    });
                }
                SubOpenItem::Rejected {
                    id,
                    generation,
                    error,
                } => {
                    let commit = self.gate.seq();
                    commit_seq.store(commit, Ordering::Relaxed);
                    entries.push(SubBatchEntry {
                        id,
                        generation,
                        bytes: sub_line(Err(error), commit).into_bytes(),
                        keep_open: false,
                    });
                }
            }
        }
        if disconnected || entries.is_empty() {
            return;
        }
        if subs.push_updates(&batch.sink, entries).is_err() {
            subs.remove_conn(batch.conn);
        }
    }

    /// Scans committed feed entries since `subs_seq` and marks every matching subscription dirty
    /// with its bounded debounce / max-wait schedule. Never drops an invalidation.
    fn capture_dirty_commits(
        &mut self,
        subs: &mut SubBook,
        subs_seq: &mut u64,
        commit_seq: &AtomicU64,
        now: Instant,
    ) {
        let current_seq = self.gate.seq();
        commit_seq.store(current_seq, Ordering::Relaxed);
        if subs.is_empty() {
            *subs_seq = current_seq;
            return;
        }
        if current_seq == *subs_seq {
            return;
        }
        let pruned = self.gate.feed_pruned_through() > *subs_seq;
        let items = if pruned {
            Vec::new()
        } else {
            self.gate.feed_items_since(*subs_seq)
        };
        *subs_seq = current_seq;
        if !pruned && items.is_empty() {
            return;
        }

        let mut dead_conns = BTreeSet::new();
        subs.next_due = None;
        for (&(conn, _sub_id), sub) in &mut subs.active {
            if !sub.sink.is_open() {
                dead_conns.insert(conn);
                continue;
            }
            if pruned || sub.deps.matches_any(&items) {
                subs.stats.dirty_marks += 1;
                match &mut sub.dirty {
                    None => {
                        sub.dirty = Some(DirtyMark {
                            first_dirty: now,
                            due_at: now + sub.policy.debounce,
                        });
                    }
                    Some(mark) => {
                        let cap = mark.first_dirty + sub.policy.max_wait;
                        mark.due_at = (now + sub.policy.debounce).min(cap);
                    }
                }
            }
            if let Some(mark) = sub.dirty {
                subs.next_due = Some(
                    subs.next_due
                        .map_or(mark.due_at, |due| due.min(mark.due_at)),
                );
            }
        }
        for conn in dead_conns {
            subs.remove_conn(conn);
        }
    }

    /// Only a timer flush has a turn budget. Barriers drain their entire match in connection order.
    fn flush_matching_dirty(
        &mut self,
        subs: &mut SubBook,
        commit_seq: &AtomicU64,
        turn: Option<(Instant, Duration)>,
        should_flush: impl Fn(ConnId, &LiveSub) -> bool,
    ) {
        if !subs.has_dirty() {
            return;
        }
        let mut dead_conns = BTreeSet::new();
        let mut pending = Vec::new();
        for (&(conn, sub_id), sub) in &subs.active {
            if !sub.sink.is_open() {
                dead_conns.insert(conn);
                continue;
            }
            if let Some(mark) = sub.dirty
                && should_flush(conn, sub)
            {
                pending.push((mark.due_at, conn, sub_id));
            }
        }
        if turn.is_some() {
            pending.sort_unstable();
        }
        let mut to_remove = Vec::new();
        let mut ready = BTreeMap::new();

        // Deduplicate read-only subscription evaluations at this single commit across identical
        // `(eval_identity, verb, args, place)` subscriptions, and cache rendered `sub.data` JSON
        // bytes across subscribers receiving the same `Done` body in the same wire format.
        let mut eval_cache = HashMap::new();
        let mut rendered_done = HashMap::new();

        for (_, conn, sub_id) in pending {
            if dead_conns.contains(&conn) {
                continue;
            }
            // Always make progress. Untouched marks retain both their age and their deadline.
            if !eval_cache.is_empty()
                && turn.is_some_and(|(start, budget)| start.elapsed() >= budget)
            {
                break;
            }
            let Some(sub) = subs.active.get_mut(&(conn, sub_id)) else {
                continue;
            };
            let eval_key = (
                sub.key.eval_identity(),
                sub.verb.clone(),
                sub.args.clone(),
                sub.place,
            );
            let (outcome, commit) = eval_cache.entry(eval_key).or_insert_with(|| {
                subs.stats.evaluations += 1;
                let outcome = self.eval_sub_body(&sub.key, &sub.verb, &sub.args, sub.place);
                (outcome, self.gate.seq())
            });
            let commit = *commit;
            commit_seq.store(commit, Ordering::Relaxed);
            let render = || self.render_sub_body(&sub.verb, &outcome.body, commit, sub.omit_raw);
            if outcome.disconnect {
                // Key revoked: discard even earlier entries buffered for this connection.
                ready.remove(&conn);
                let _ = sub
                    .sink
                    .push_sub(sub_id, sub.generation, render(), false, true);
                subs.stats.pushes_sent += 1;
                dead_conns.insert(conn);
                continue;
            }
            sub.deps = outcome.deps.clone();
            sub.dirty = None;
            if outcome.keep_open && outcome.body == sub.last_sent {
                subs.stats.dedup_skips += 1;
                continue;
            }
            let bytes = if let SubBody::Done { output, partial } = &outcome.body {
                let key = (
                    sub.verb.clone(),
                    output.clone(),
                    *partial,
                    commit,
                    sub.omit_raw,
                );
                rendered_done.entry(key).or_insert_with(render).clone()
            } else {
                render()
            };
            if outcome.keep_open {
                sub.last_sent = outcome.body.clone();
            } else {
                to_remove.push((conn, sub_id));
            }
            let (_, entries) = ready
                .entry(conn)
                .or_insert_with(|| (sub.sink.clone(), Vec::new()));
            entries.push(SubBatchEntry {
                id: sub_id,
                generation: sub.generation,
                bytes,
                keep_open: outcome.keep_open,
            });
        }

        // A slice can interleave connections. Flush each connection's entries in evaluation order.
        for (conn, (sink, entries)) in ready {
            if subs.push_updates(&sink, entries).is_err() {
                dead_conns.insert(conn);
            }
        }
        for key in to_remove {
            subs.active.remove(&key);
        }
        subs.refresh_deadline();
        for conn in dead_conns {
            subs.remove_conn(conn);
        }
    }

    /// Marks subscriptions affected by commits since `subs_seq` and immediately flushes any
    /// zero-debounce or already-due subscriptions.
    pub(super) fn notify_subscriptions(
        &mut self,
        subs: &mut SubBook,
        subs_seq: &mut u64,
        commit_seq: &AtomicU64,
    ) {
        self.notify_subscriptions_at(subs, subs_seq, commit_seq, None, false, Instant::now());
    }

    /// Marks subscriptions affected by commits since `subs_seq` and immediately flushes:
    /// - all dirty subscriptions on `committing_conn` (so causal order holds before `rpc.response`),
    /// - all dirty subscriptions everywhere when `force_immediate` is true (e.g. key revocation),
    /// - all `coalesce_ms: 0` or already-due subscriptions.
    pub(super) fn notify_subscriptions_after(
        &mut self,
        subs: &mut SubBook,
        subs_seq: &mut u64,
        commit_seq: &AtomicU64,
        committing_conn: Option<ConnId>,
        force_immediate: bool,
    ) {
        self.notify_subscriptions_at(
            subs,
            subs_seq,
            commit_seq,
            committing_conn,
            force_immediate,
            Instant::now(),
        );
    }

    pub(super) fn notify_subscriptions_at(
        &mut self,
        subs: &mut SubBook,
        subs_seq: &mut u64,
        commit_seq: &AtomicU64,
        committing_conn: Option<ConnId>,
        force_immediate: bool,
        now: Instant,
    ) {
        self.capture_dirty_commits(subs, subs_seq, commit_seq, now);
        if !force_immediate
            && committing_conn.is_none()
            && !subs.next_due.is_some_and(|due| due <= now)
        {
            return;
        }
        self.flush_matching_dirty(subs, commit_seq, None, |conn, sub| {
            force_immediate
                || committing_conn == Some(conn)
                || sub.policy.is_immediate()
                || sub.dirty.is_some_and(|mark| mark.due_at <= now)
        });
    }

    /// Runs one turn of dirty subscriptions whose debounce or max-wait deadline has expired.
    pub(super) fn flush_due_subscriptions(
        &mut self,
        subs: &mut SubBook,
        subs_seq: &mut u64,
        commit_seq: &AtomicU64,
    ) {
        self.flush_due_subscriptions_at(subs, subs_seq, commit_seq, Instant::now());
    }

    pub(super) fn flush_due_subscriptions_at(
        &mut self,
        subs: &mut SubBook,
        subs_seq: &mut u64,
        commit_seq: &AtomicU64,
        now: Instant,
    ) {
        self.flush_due_subscriptions_at_with_budget(
            subs,
            subs_seq,
            commit_seq,
            now,
            FLUSH_TURN_BUDGET,
        );
    }

    fn flush_due_subscriptions_at_with_budget(
        &mut self,
        subs: &mut SubBook,
        subs_seq: &mut u64,
        commit_seq: &AtomicU64,
        now: Instant,
        budget: Duration,
    ) {
        // `now` selects the due set; count actual time spent on this turn, including capture.
        let started = Instant::now();
        self.capture_dirty_commits(subs, subs_seq, commit_seq, now);
        if subs.next_due.is_some_and(|due| due <= now) {
            self.flush_matching_dirty(subs, commit_seq, Some((started, budget)), |_, sub| {
                sub.dirty.is_some_and(|mark| mark.due_at <= now)
            });
        }
    }

    /// Explicit per-connection barrier flush (`sub.flush`, `sub.open`, `sub.open_batch`, `rpc.batch`).
    pub(super) fn flush_conn_subscriptions(
        &mut self,
        conn: ConnId,
        subs: &mut SubBook,
        subs_seq: &mut u64,
        commit_seq: &AtomicU64,
    ) {
        let now = Instant::now();
        self.capture_dirty_commits(subs, subs_seq, commit_seq, now);
        self.flush_matching_dirty(subs, commit_seq, None, |c, _| c == conn);
    }

    /// Deterministic global flush barrier (called on commit-quiet before background ticks and
    /// before orderly host close so no pending dirty invalidation is ever dropped).
    pub(super) fn flush_all_subscriptions(
        &mut self,
        subs: &mut SubBook,
        subs_seq: &mut u64,
        commit_seq: &AtomicU64,
    ) {
        let now = Instant::now();
        self.capture_dirty_commits(subs, subs_seq, commit_seq, now);
        self.flush_matching_dirty(subs, commit_seq, None, |_, _| true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::door::{
        Asked, What,
        read_pool::tests::put_record,
        ws_rpc::{
            Route,
            tests::{Bench, Frames, connected, invitation},
        },
    };
    use crate::ws::tests::read_whole;
    use core_gate::core_body::part_b::people::{
        INVITE, READ as PEOPLE_READ, READ_INVITATIONS, REMOVE_KEY, RemoveKeyArgs,
    };
    use core_people::PersonKind;
    use std::{
        io,
        sync::{Arc, mpsc},
        thread,
    };
    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }
    use tungstenite::{Message, protocol::frame::coding::CloseCode};

    // Serve the real peer but keep the writer queue under the test clock.
    struct Readers {
        bench: Bench,
        revoke: RemoveKeyArgs,
        key: BoundKey,
        route: Route,
        requests: mpsc::Receiver<Asked>,
        peers: BTreeMap<u64, (Frames, thread::JoinHandle<io::Result<()>>)>,
        book: SubBook,
        seq: u64,
    }

    impl Readers {
        fn new() -> Self {
            let mut bench = Bench::open();
            let (person, key, bound) = bench.subscriber();
            let (send, requests) = mpsc::channel();
            let seq = bench.host.gate.seq();
            let route = Route::with_commit(
                send,
                Arc::default(),
                bench.host.forms.clone(),
                Arc::new(seq.into()),
            );
            Self {
                bench,
                revoke: RemoveKeyArgs {
                    person,
                    key: key.public(),
                },
                key: bound,
                route,
                requests,
                peers: BTreeMap::new(),
                book: SubBook::default(),
                seq,
            }
        }

        fn peer(&mut self, conn: u64) -> &mut Frames {
            &mut self
                .peers
                .entry(conn)
                .or_insert_with(|| connected(&self.route, self.key.clone()))
                .0
        }

        fn open(&mut self, conn: u64, id: u64, verb: Name, ms: Option<u64>) -> SubOpen {
            let request = json!({"verb": verb.as_str(), "coalesce_ms": ms});
            self.peer(conn).send("sub.open", id, request);
            let asked = self.requests.recv_timeout(Duration::from_secs(10)).unwrap();
            let What::SubOpen(open) = asked.what else {
                panic!("expected sub.open")
            };
            assert_eq!((open.conn, open.id), (ConnId(conn), id));
            *open
        }

        fn read(&mut self, conn: u64, kind: &str, id: u64) -> Value {
            let frame = read_whole(&mut self.peer(conn).0);
            assert_eq!((frame.kind.as_str(), frame.id), (kind, id));
            serde_json::from_slice(&frame.payload).unwrap()
        }

        fn update(&mut self, conn: u64, id: u64) -> Value {
            let data = self.read(conn, "sub.data", id);
            assert_eq!(data["commit"], self.bench.host.gate.seq());
            assert_eq!(data["result"]["answer"], "done", "{data}");
            data["result"]["output"].clone()
        }

        fn listen(&mut self, id: u64, verb: Name, ms: Option<u64>) {
            let open = self.open(1, id, verb, ms);
            self.answer(open);
            self.update(1, id);
        }

        fn answer(&mut self, open: SubOpen) {
            self.bench.host.answer_sub_open(
                open,
                &mut self.book,
                &mut self.seq,
                &self.route.commit,
            );
        }

        fn invite(&mut self, label: &str) {
            self.bench.ann(INVITE, invitation(PersonKind::Agent, label));
        }

        fn capture(&mut self, now: Instant) {
            self.bench.host.capture_dirty_commits(
                &mut self.book,
                &mut self.seq,
                &self.route.commit,
                now,
            );
        }

        fn notify(&mut self, now: Instant) {
            self.bench.host.notify_subscriptions_at(
                &mut self.book,
                &mut self.seq,
                &self.route.commit,
                None,
                false,
                now,
            );
        }

        fn flush(&mut self) {
            self.bench.host.flush_all_subscriptions(
                &mut self.book,
                &mut self.seq,
                &self.route.commit,
            );
        }

        fn turn(&mut self, now: Instant, budget: Duration) {
            self.bench.host.flush_due_subscriptions_at_with_budget(
                &mut self.book,
                &mut self.seq,
                &self.route.commit,
                now,
                budget,
            );
        }

        fn stop(self) {
            for (mut peer, server) in self.peers.into_values() {
                peer.0.close(None).unwrap();
                server.join().unwrap().unwrap();
            }
        }
    }

    #[test]
    fn plain_sub_open_without_batch_opt_in_sends_sub_data_not_sub_batch() {
        let mut readers = Readers::new();
        for (id, ms) in [(1, Some(0)), (2, Some(0)), (3, None)] {
            readers.listen(id, READ_INVITATIONS, ms);
        }
        readers.invite("LegacyAgent");
        readers.flush();
        for id in 1..=3 {
            readers.update(1, id);
        }
        readers.stop();
    }

    #[test]
    fn oversized_sub_close_returns_an_rpc_error_and_keeps_subscriptions_live() {
        let mut readers = Readers::new();
        readers.listen(1, READ_INVITATIONS, None);
        let close = json!({"ids": (1..=257).collect::<Vec<_>>()});
        readers.peer(1).send("sub.close_batch", 42, close);
        assert_eq!(readers.read(1, "rpc.response", 42)["error"]["code"], -32600);
        readers.invite("Still live");
        readers.flush();
        readers.update(1, 1);
        readers.stop();
    }

    #[test]
    fn large_updates_split_into_ordered_individual_answers_on_a_batch_wire() {
        let mut readers = Readers::new();
        let mut entries = Vec::new();
        let bytes = sub_line(Ok(json!({"text":"x".repeat(600*1024)})), 1).into_bytes();
        for id in 1..=2 {
            readers.listen(id, READ_INVITATIONS, Some(16));
            let sub = &readers.book.active[&(ConnId(1), id)];
            entries.push(SubBatchEntry {
                id,
                generation: sub.generation,
                bytes: bytes.clone(),
                keep_open: true,
            });
        }
        let sink = &readers.book.active[&(ConnId(1), 1)].sink;
        sink.push_sub_batch(entries, false).unwrap();
        for id in 1..=2 {
            let frame = read_whole(&mut readers.peer(1).0);
            assert_eq!((frame.kind.as_str(), frame.id), ("sub.data", id));
            assert_eq!(frame.payload, bytes);
        }
        readers.stop();
    }

    #[test]
    fn burst_coalesces_into_one_eval_and_respects_max_wait_and_batch_frame() {
        for budget in [FLUSH_TURN_BUDGET, Duration::ZERO] {
            let mut readers = Readers::new();
            readers.listen(1, READ_INVITATIONS, None);
            readers.listen(2, PEOPLE_READ, None);
            let start = Instant::now();
            for (round, count, gap, due, total) in [(1, 10, 2, 40, 10), (2, 6, 10, 50, 16)] {
                let at = start + ms(round * 100);
                for i in 0..count {
                    let now = at + ms(i * gap);
                    readers.invite(&format!("Agent-{round}-{i}"));
                    let before = readers.book.stats().evaluations;
                    if budget.is_zero() {
                        readers.capture(now);
                    } else {
                        readers.notify(now);
                        let hit_cap = round == 2 && i == 5;
                        assert_eq!(readers.book.stats().evaluations > before, hit_cap);
                    }
                }
                if round == 1 {
                    assert!(readers.book.stats().dirty_marks >= 10);
                    assert!(readers.book.has_dirty());
                }
                let mut turns = 0;
                while readers.book.has_dirty() && turns < 2 {
                    readers.turn(at + ms(due), budget);
                    turns += 1;
                }
                if budget.is_zero() {
                    assert_eq!(turns, 2);
                }
                assert!(!readers.book.has_dirty());
                let stats = readers.book.stats();
                assert_eq!(stats.evaluations, round * 2);
                assert_eq!(stats.pushes_sent, round);
                assert_eq!(stats.dedup_skips, round);
                let list = readers.update(1, 1);
                assert_eq!(list["invitations"].as_array().unwrap().len(), total);
            }

            readers.invite("At sixty");
            readers.notify(start + ms(260));
            let open = readers.open(1, 3, READ_INVITATIONS, Some(16));
            readers.answer(open);
            // The pending push precedes the new snapshot.
            for id in [1, 3] {
                readers.update(1, id);
            }
            let before = readers.book.stats().evaluations;
            readers.invite("Together");
            readers.flush();
            let batch = readers.peer(1).read("sub.batch");
            let items = batch["items"].as_array().unwrap();
            assert_eq!(items.len(), 2);
            assert_eq!(items[0]["id"], 1);
            assert_eq!(items[1]["id"], 3);
            let stats = readers.book.stats();
            assert_eq!(stats.batch_frames_sent, 1);
            assert_eq!(stats.evaluations - before, 2);

            readers.bench.ann(REMOVE_KEY, &readers.revoke);
            readers.bench.host.notify_subscriptions_after(
                &mut readers.book,
                &mut readers.seq,
                &readers.route.commit,
                None,
                true,
            );
            assert!(readers.book.is_empty());
            let (mut peer, server) = readers.peers.remove(&1).unwrap();
            let revoked = read_whole(&mut peer.0);
            let refusal: Value = serde_json::from_slice(&revoked.payload).unwrap();
            assert_eq!(refusal["error"]["data"]["word"], "people.key_not_bound");
            let Message::Close(Some(close)) = peer.0.read().unwrap() else {
                panic!("missing policy close")
            };
            assert_eq!(close.code, CloseCode::Policy);
            server.join().unwrap().unwrap();
        }
    }

    #[test]
    fn tight_turns_deliver_every_due_subscription_oldest_first() {
        let mut readers = Readers::new();
        let order = [(2, 2, 5), (1, 2, 10), (2, 1, 10), (1, 1, 20)];
        for (conn, id, delay) in order.into_iter().rev() {
            let open = readers.open(conn, id, READ_INVITATIONS, Some(delay));
            readers.bench.host.register_sub_for_batch(
                open,
                &mut readers.book,
                &readers.route.commit,
            );
        }
        readers.invite("Burst");
        let at = Instant::now();
        readers.capture(at);
        let now = at + ms(20);
        for (n, (conn, id, delay)) in order.into_iter().enumerate() {
            let key = (ConnId(conn), id);
            let mark = readers.book.active[&key].dirty.unwrap();
            assert_eq!(mark.first_dirty, at);
            assert_eq!(mark.due_at, at + ms(delay));
            assert_eq!(readers.book.next_due, Some(mark.due_at));
            readers.turn(now, Duration::ZERO);
            let stats = readers.book.stats();
            assert_eq!(stats.evaluations, n as u64 + 1);
            assert_eq!(stats.pushes_sent, n as u64 + 1);
            assert!(readers.book.active[&key].dirty.is_none());
            if n + 1 < order.len() {
                assert_eq!(readers.book.next_flush_in(now), Some(Duration::ZERO));
            }
            readers.update(conn, id);
        }
        assert!(!readers.book.has_dirty());
        readers.stop();
    }

    #[test]
    fn connection_and_global_barriers_drain_their_entire_backlog_after_a_yield() {
        let mut readers = Readers::new();
        for conn in 1..=2 {
            for id in 1..=3 {
                let open = readers.open(conn, id, READ_INVITATIONS, None);
                readers.answer(open);
                readers.update(conn, id);
            }
        }
        readers.invite("Barrier");
        let at = Instant::now();
        readers.capture(at);
        readers.turn(at + ms(DEFAULT_COALESCE_MS), Duration::ZERO);
        assert_eq!(readers.book.stats().pushes_sent, 1);
        readers.bench.host.flush_conn_subscriptions(
            ConnId(1),
            &mut readers.book,
            &mut readers.seq,
            &readers.route.commit,
        );
        assert_eq!(readers.book.stats().pushes_sent, 3);
        for (&(conn, _), sub) in &readers.book.active {
            assert_eq!(sub.dirty.is_some(), conn == ConnId(2));
        }
        for id in 1..=3 {
            readers.update(1, id);
        }
        readers.flush();
        assert_eq!(readers.book.stats().pushes_sent, 6);
        assert!(!readers.book.has_dirty());
        for id in 1..=3 {
            readers.update(2, id);
        }
        readers.stop();
    }

    #[test]
    fn unrelated_record_commit_neither_marks_nor_reevaluates_an_active_subscription() {
        let mut readers = Readers::new();
        let place = Place::whole_world(proofs_host::seats::id("subscriber"));
        let mut open = readers.open(1, 1, READ_INVITATIONS, None);
        open.place = place;
        readers.answer(open);
        readers.update(1, 1);
        readers.bench.act(put_record("unrelated"));
        let items = readers.bench.host.gate.feed_items_since(readers.seq);
        assert!(
            items
                .iter()
                .any(|i| i.entry.key.table == core_rows::memory::TABLE_RECORD && i.place != place)
        );
        readers.flush();
        assert_eq!(readers.seq, readers.bench.host.gate.seq());
        assert_eq!(readers.book.stats().dirty_marks, 0);
        assert_eq!(readers.book.stats().evaluations, 0);
        readers.stop();
    }

    #[test]
    fn coalesce_policy_validates_bounds_and_zero_immediate_mode() {
        let mut readers = Readers::new();
        for (id, delay, policy) in [
            (1, Some(0), CoalescePolicy::immediate()),
            (2, None, CoalescePolicy::default()),
        ] {
            let open = readers.open(1, id, READ_INVITATIONS, delay);
            assert_eq!(open.policy, policy);
            readers.answer(open);
            readers.update(1, id);
        }
        let long = readers.open(1, 3, READ_INVITATIONS, Some(100));
        assert_eq!(long.policy.debounce, ms(DEFAULT_MAX_WAIT_MS));
        readers.answer(long);
        readers.update(1, 3);
        for (name, limit) in [
            ("coalesce_ms", MAX_COALESCE_MS),
            ("max_wait_ms", MAX_MAX_WAIT_MS),
        ] {
            let request = json!({"verb": READ_INVITATIONS.as_str(), (name): limit+1});
            readers.peer(1).send("sub.open", 4, request);
            let reply = readers.read(1, "sub.data", 4);
            assert_eq!(reply["error"]["code"], -32602);
            assert!(reply["error"]["message"].as_str().unwrap().contains(name));
            assert!(readers.requests.try_recv().is_err());
        }
        readers.stop();
    }
}
