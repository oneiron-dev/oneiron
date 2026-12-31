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

use super::refused_call_for_declared;
use crate::Host;
use crate::ws::{self, SubBatchEntry};
use core_base::register::Name;
use core_gate::call::{BoundKey, ReadDeps, SubscriptionEval};
use core_rows::scope::Place;
use serde_json::{Value, json};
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
        let mut out = Vec::with_capacity(self.items.len());
        for item in &self.items {
            out.push(
                item.verb()
                    .map(|v| v.as_str().to_owned())
                    .unwrap_or_else(|| "-".into()),
            );
        }
        if out.is_empty() {
            "-".into()
        } else {
            out.join("+")
        }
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
    let id = Value::from(1);
    match answered {
        Ok(value) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": value,
            "commit": commit,
        }),
        Err((code, message, data)) => {
            let mut err = json!({"code": code, "message": message});
            if let Some(data) = data {
                err["data"] = data;
            }
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": err,
                "commit": commit,
            })
        }
    }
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
                let (code, message, data) = refused_call_for_declared(verb, refusal, None, |k| {
                    self.key_admitted_by_known_decl(verb, k)
                });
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
                let (code, message, data) = refused_call_for_declared(verb, refusal, None, |k| {
                    self.key_admitted_by_known_decl(verb, k)
                });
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
pub(in crate::door) mod tests {
    use super::*;
    use crate::door::ws_rpc::tests::Bench;
    use crate::ws::{Answer, Complete, DoorHandler, Limits, Sink, Wire};
    use core_gate::core_body::part_b::people::{
        INVITE, InviteArgs, READ as PEOPLE_READ, READ_INVITATIONS, REMOVE_KEY, RemoveKeyArgs,
    };
    use core_people::PersonKind;
    use host_door_client::ws::Frame as ClientFrame;
    use std::io;
    use std::num::NonZeroUsize;
    use std::os::unix::net::UnixStream;
    use std::sync::mpsc;
    use std::thread;
    use tungstenite::protocol::Role;
    use tungstenite::{Message, WebSocket};

    impl Bench {
        fn invite_agent(&mut self, label: &str) {
            let invite = InviteArgs {
                kind: PersonKind::Agent,
                label: label.into(),
                lasts: 86_400_000,
                by_link: false,
                asks_account: false,
            };
            self.ann(INVITE, invite);
        }
    }

    pub(in crate::door) fn socket_pair() -> (WebSocket<UnixStream>, Wire<UnixStream>) {
        let (client_s, server_s) = UnixStream::pair().expect("pair");
        for s in [&client_s, &server_s] {
            s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            s.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
        }
        let limits = Limits {
            decoded: Some(1 << 20),
            threshold: 1 << 20,
            chunk: NonZeroUsize::new(64 * 1024).unwrap(),
        };
        let wire = Wire::new(
            WebSocket::from_raw_socket(server_s, Role::Server, None),
            limits,
            Vec::new(),
        );
        let client = WebSocket::from_raw_socket(client_s, Role::Client, None);
        (client, wire)
    }

    fn spawn_sink_pump() -> (WebSocket<UnixStream>, Sink, thread::JoinHandle<()>) {
        let (mut client, mut wire) = socket_pair();
        let (sink_tx, sink_rx) = mpsc::channel();
        struct GrabSink(Option<mpsc::Sender<Sink>>);
        impl DoorHandler for GrabSink {
            fn on_rpc(&mut self, _: Vec<u8>, c: Complete<Answer>) -> io::Result<()> {
                c(Vec::new().into())
            }
            fn on_sub_open(
                &mut self,
                id: u64,
                gen_id: u64,
                _: Vec<u8>,
                sink: Sink,
            ) -> io::Result<()> {
                if let Some(tx) = self.0.take() {
                    let _ = tx.send(sink.clone());
                }
                sink.push_sub(
                    id,
                    gen_id,
                    br#"{"jsonrpc":"2.0","id":1,"result":{"ok":true},"commit":0}"#.to_vec(),
                    true,
                    false,
                )
            }
            fn on_sub_close(&mut self, _: u64, _: u64) -> io::Result<()> {
                Ok(())
            }
            fn on_close(&mut self) {}
        }
        let handle = thread::spawn(move || {
            let mut h = GrabSink(Some(sink_tx));
            let _ = wire.pump_door(&mut h);
        });
        // Register ids 1..=3 on DoorRoute so sub.data and sub.batch frames pass generation checks.
        for id in 1..=3u64 {
            let f = ClientFrame {
                kind: "sub.open".into(),
                id,
                seq: 0,
                last: None,
                payload: Vec::new(),
            };
            client.send(Message::binary(f.encode().unwrap())).unwrap();
            let _ = client.read().unwrap();
        }
        let sink = sink_rx.recv().expect("sink");
        (client, sink, handle)
    }

    /// Runs `turn` until no subscription is dirty, and tells how many turns that took. A timer turn
    /// yields once its budget is spent, on a loaded host after every single subscription: so this
    /// allows one turn for each subscription and one more, and never spins.
    fn drain_turns(subs: &mut SubBook, mut turn: impl FnMut(&mut SubBook)) -> usize {
        let most = subs.active.len() + 1;
        let mut turns = 0;
        while subs.has_dirty() && turns < most {
            turn(subs);
            turns += 1;
        }
        turns
    }

    #[test]
    fn plain_sub_open_without_batch_opt_in_sends_sub_data_not_sub_batch() {
        let mut bench = Bench::open();
        let (_, _key, bound) = bench.subscriber();
        let (mut client, sink, server) = spawn_sink_pump();
        let mut subs = SubBook::default();
        let mut seq = bench.host.gate.seq();
        let commit = AtomicU64::new(seq);
        for (id, ms) in [(1, Some(0)), (2, Some(0)), (3, None)] {
            let open = SubOpen {
                conn: ConnId(1),
                id,
                generation: id,
                key: bound.clone(),
                verb: READ_INVITATIONS,
                args: Vec::new(),
                place: core_vault::log::log_place(),
                policy: CoalescePolicy::from_options(ms, None).unwrap(),
                omit_raw: false,
                sink: sink.clone(),
            };
            bench
                .host
                .answer_sub_open(open, &mut subs, &mut seq, &commit);
            client.read().unwrap(); // initial snapshot
        }
        bench.invite_agent("LegacyAgent");
        bench
            .host
            .flush_all_subscriptions(&mut subs, &mut seq, &commit);
        for id in 1..=3 {
            let Message::Binary(raw) = client.read().unwrap() else {
                panic!("missing subscription update");
            };
            let frame = ClientFrame::decode(&raw).unwrap();
            assert_eq!((frame.kind.as_str(), frame.id), ("sub.data", id));
            let data: Value = serde_json::from_slice(&frame.payload).unwrap();
            assert_eq!(data["commit"], bench.host.gate.seq());
        }
        client.close(None).unwrap();
        server.join().unwrap();
    }

    #[test]
    fn oversized_sub_close_returns_an_rpc_error_and_keeps_subscriptions_live() {
        let (mut client, sink, server) = spawn_sink_pump();
        let close = ClientFrame {
            kind: "sub.close_batch".into(),
            id: 42,
            seq: 0,
            last: None,
            payload: serde_json::to_vec(&json!({"ids":(1..=257).collect::<Vec<_>>()})).unwrap(),
        };
        client
            .send(Message::binary(close.encode().unwrap()))
            .unwrap();
        let Message::Binary(raw) = client.read().unwrap() else {
            panic!("expected an RPC error");
        };
        let error = ClientFrame::decode(&raw).unwrap();
        assert_eq!((error.kind.as_str(), error.id), ("rpc.response", 42));
        let reply: Value = serde_json::from_slice(&error.payload).unwrap();
        assert_eq!(reply["error"]["code"], -32600);
        sink.push_sub(1, 1, sub_line(Ok(json!({})), 7).into_bytes(), true, false)
            .unwrap();
        let Message::Binary(raw) = client.read().unwrap() else {
            panic!("subscription lost after refusal");
        };
        let frame = ClientFrame::decode(&raw).unwrap();
        assert_eq!((frame.kind.as_str(), frame.id), ("sub.data", 1));
        client.close(None).unwrap();
        server.join().unwrap();
    }

    #[test]
    fn large_updates_split_into_ordered_individual_answers_on_a_batch_wire() {
        let (mut client, sink, server) = spawn_sink_pump();
        sink.enable_sub_batch();
        let bytes = sub_line(Ok(json!({"text":"x".repeat(600 * 1024)})), 1).into_bytes();
        let entries = (1..=2)
            .map(|id| SubBatchEntry {
                id,
                generation: id,
                bytes: bytes.clone(),
                keep_open: true,
            })
            .collect();
        sink.push_sub_batch(entries, false).unwrap();
        for id in 1..=2 {
            let mut size = 0;
            loop {
                let Message::Binary(raw) = client.read().unwrap() else {
                    panic!("missing update");
                };
                let part = ClientFrame::decode(&raw).unwrap();
                assert_eq!((part.kind.as_str(), part.id), ("sub.data", id));
                size += part.payload.len();
                if part.last == Some(true) {
                    break;
                }
            }
            assert_eq!(size, bytes.len());
        }
        client.close(None).unwrap();
        server.join().unwrap();
    }

    #[test]
    fn burst_coalesces_into_one_eval_and_respects_max_wait_and_batch_frame() {
        let mut bench = Bench::open();
        let (mia, mia_key, bound) = bench.subscriber();
        let (mut client, sink, server) = spawn_sink_pump();
        let mut subs = SubBook::default();
        let mut subs_seq = bench.host.gate.seq();
        let commit_seq = AtomicU64::new(subs_seq);

        // Open 2 debounced subscriptions (ids 1 & 2) with 16ms debounce / 50ms max_wait.
        for (id, verb) in [(1u64, READ_INVITATIONS), (2u64, PEOPLE_READ)] {
            let open = SubOpen {
                conn: ConnId(1),
                id,
                generation: id,
                key: bound.clone(),
                verb,
                args: Vec::new(),
                place: core_vault::log::log_place(),
                policy: CoalescePolicy::default(),
                omit_raw: false,
                sink: sink.clone(),
            };
            bench
                .host
                .answer_sub_open(open, &mut subs, &mut subs_seq, &commit_seq);
            let Message::Binary(raw) = client.read().unwrap() else {
                panic!("initial sub.data");
            };
            assert_eq!(ClientFrame::decode(&raw).unwrap().kind, "sub.data");
        }

        // Rapid burst of 10 commits spaced 2 ms apart (all within debounce window -> 0 evaluations yet!).
        let t0 = Instant::now();
        for i in 0..10u64 {
            bench.invite_agent(&format!("BurstAgent-{i}"));
            bench.host.notify_subscriptions_at(
                &mut subs,
                &mut subs_seq,
                &commit_seq,
                None,
                false,
                t0 + Duration::from_millis(i * 2),
            );
        }
        assert_eq!(
            subs.stats().evaluations,
            0,
            "rapid commits within debounce window must coalesce without eager re-evaluation"
        );
        assert!(subs.stats().dirty_marks >= 10);
        assert!(subs.has_dirty());

        // Advance past debounce window -> single evaluation & single flush!
        // One turn may spend its budget on the first sub and leave the second for the next turn.
        drain_turns(&mut subs, |subs| {
            bench.host.flush_due_subscriptions_at(
                subs,
                &mut subs_seq,
                &commit_seq,
                t0 + Duration::from_millis(40),
            );
        });
        assert!(!subs.has_dirty());
        assert_eq!(
            subs.stats().evaluations,
            2,
            "1 eval per affected sub for all 10 commits"
        );
        // READ_INVITATIONS changed while PEOPLE_READ stayed semantically identical (deduped!).
        assert_eq!(subs.stats().pushes_sent, 1);
        assert_eq!(subs.stats().dedup_skips, 1);
        let Message::Binary(raw) = client.read().unwrap() else {
            panic!("coalesced push");
        };
        let frame = ClientFrame::decode(&raw).unwrap();
        assert_eq!(frame.kind, "sub.data");
        assert_eq!(frame.id, 1);
        let body: Value = serde_json::from_slice(&frame.payload).unwrap();
        assert_eq!(
            body["result"]["output"]["invitations"]
                .as_array()
                .unwrap()
                .len(),
            10
        );

        // Continuous burst exceeding 50ms max_wait cap forces flush even while commits keep arriving.
        let t1 = t0 + Duration::from_millis(100);
        let mut flushed_before_cap = false;
        for step in 0..=6u64 {
            bench.invite_agent(&format!("CapAgent-{step}"));
            let now = t1 + Duration::from_millis(step * 10);
            let evals_before = subs.stats().evaluations;
            bench.host.notify_subscriptions_at(
                &mut subs,
                &mut subs_seq,
                &commit_seq,
                None,
                false,
                now,
            );
            if step < 5 {
                assert_eq!(subs.stats().evaluations, evals_before);
            } else if step == 5 {
                assert!(
                    subs.stats().evaluations > evals_before,
                    "max_wait cap must flush at 50ms"
                );
                flushed_before_cap = true;
                // This flush has no turn budget today. Should it ever yield between the two due
                // subs, the rest leaves here, before step 6 marks them again.
                drain_turns(&mut subs, |subs| {
                    bench
                        .host
                        .flush_due_subscriptions_at(subs, &mut subs_seq, &commit_seq, now);
                });
                assert!(!subs.has_dirty());
            }
        }
        assert!(flushed_before_cap);
        let _ = client.read().unwrap();

        // Open a second READ_INVITATIONS sub on id=3 so 2 subs change together -> ONE `sub.batch` frame!
        let open3 = SubOpen {
            conn: ConnId(1),
            id: 3,
            generation: 3,
            key: bound.clone(),
            verb: READ_INVITATIONS,
            args: Vec::new(),
            place: core_vault::log::log_place(),
            policy: CoalescePolicy::from_options(Some(16), None).unwrap(),
            omit_raw: false,
            sink: sink.clone(),
        };
        bench
            .host
            .answer_sub_open(open3, &mut subs, &mut subs_seq, &commit_seq);
        let _ = client.read().unwrap(); // drain pending from step 6
        let _ = client.read().unwrap(); // initial snapshot for sub 3

        let before = subs.stats().evaluations;
        bench.invite_agent("TogetherAgent");
        bench
            .host
            .flush_all_subscriptions(&mut subs, &mut subs_seq, &commit_seq);
        let Message::Binary(raw) = client.read().unwrap() else {
            panic!("coalesced sub.batch");
        };
        let frame = ClientFrame::decode(&raw).unwrap();
        assert_eq!(
            frame.kind, "sub.batch",
            "2+ changed subs on same connection must flush in ONE sub.batch frame"
        );
        let batch: Value = serde_json::from_slice(&frame.payload).unwrap();
        let items = batch["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["id"], 1);
        assert_eq!(items[1]["id"], 3);
        assert_eq!(subs.stats().batch_frames_sent, 1);
        // Both copies of READ_INVITATIONS share one evaluation; PEOPLE_READ needs the other.
        assert_eq!(subs.stats().evaluations - before, 2);

        // Revoking Mia's key + immediate flush evicts ALL her subs and closes the wire.
        bench.ann(
            REMOVE_KEY,
            RemoveKeyArgs {
                person: mia,
                key: mia_key.public(),
            },
        );
        bench
            .host
            .notify_subscriptions_after(&mut subs, &mut subs_seq, &commit_seq, None, true);
        assert!(subs.is_empty(), "revoked connection evicted from SubBook");
        let Message::Binary(raw) = client.read().unwrap() else {
            panic!("revocation refusal");
        };
        let revoked = ClientFrame::decode(&raw).unwrap();
        let revoked_json: Value = serde_json::from_slice(&revoked.payload).unwrap();
        assert_eq!(
            revoked_json["error"]["data"]["word"],
            "people.key_not_bound"
        );
        assert!(matches!(client.read().unwrap(), Message::Close(_)));
        server.join().unwrap();
    }

    fn invitations(conn: u64, id: u64, key: &BoundKey, sink: &Sink) -> SubOpen {
        SubOpen {
            conn: ConnId(conn),
            id,
            generation: id,
            key: key.clone(),
            verb: READ_INVITATIONS,
            args: Vec::new(),
            place: core_vault::log::log_place(),
            policy: CoalescePolicy::default(),
            omit_raw: false,
            sink: sink.clone(),
        }
    }

    /// Both drains of `burst_coalesces_into_one_eval_and_respects_max_wait_and_batch_frame`, on a
    /// host so loaded that every turn yields after one subscription.
    #[test]
    fn burst_drains_identically_when_every_turn_yields_after_one_subscription() {
        let mut bench = Bench::open();
        let (_, _, key) = bench.subscriber();
        let (mut client, sink, server) = spawn_sink_pump();
        let mut subs = SubBook::default();
        let mut seq = bench.host.gate.seq();
        let commit = AtomicU64::new(seq);
        for (id, verb) in [(1, READ_INVITATIONS), (2, PEOPLE_READ)] {
            let mut open = invitations(1, id, &key, &sink);
            open.verb = verb;
            bench.host.register_sub_for_batch(open, &mut subs, &commit);
        }
        let t0 = Instant::now();
        let mut invited = 0;
        // Round, commits, ms between them, ms to the drain: after the debounce, then at max_wait.
        for (round, commits, gap, due) in [(1, 10, 2, 40), (2, 6, 10, 50)] {
            let start = t0 + Duration::from_millis(round * 100);
            for i in 0..commits {
                bench.invite_agent(&format!("Agent-{round}-{i}"));
                let now = start + Duration::from_millis(i * gap);
                bench
                    .host
                    .capture_dirty_commits(&mut subs, &mut seq, &commit, now);
            }
            let turns = drain_turns(&mut subs, |subs| {
                bench.host.flush_due_subscriptions_at_with_budget(
                    subs,
                    &mut seq,
                    &commit,
                    start + Duration::from_millis(due),
                    Duration::ZERO,
                );
            });
            assert_eq!(turns, 2, "one turn for each due subscription");
            assert!(!subs.has_dirty());
            assert_eq!(subs.stats().evaluations, round * 2);
            assert_eq!(subs.stats().pushes_sent, round);
            assert_eq!(subs.stats().dedup_skips, round);
            let Message::Binary(raw) = client.read().unwrap() else {
                panic!("coalesced push");
            };
            let frame = ClientFrame::decode(&raw).unwrap();
            assert_eq!((frame.kind.as_str(), frame.id), ("sub.data", 1));
            let body: Value = serde_json::from_slice(&frame.payload).unwrap();
            let listed = body["result"]["output"]["invitations"].as_array().unwrap();
            invited += commits;
            assert_eq!(listed.len() as u64, invited);
        }
        client.close(None).unwrap();
        server.join().unwrap();
    }

    #[test]
    fn tight_turns_deliver_every_due_subscription_oldest_first() {
        let mut bench = Bench::open();
        let (_, _, key) = bench.subscriber();
        let (mut a, first, server_a) = spawn_sink_pump();
        let (mut b, second, server_b) = spawn_sink_pump();
        let mut subs = SubBook::default();
        let mut seq = bench.host.gate.seq();
        let commit = AtomicU64::new(seq);
        // Interleave the connections and make the higher subscription ids due first.
        let order = [(2, 2, 5), (1, 2, 10), (2, 1, 10), (1, 1, 20)];
        for (conn, id, ms) in order {
            let sink = if conn == 1 { &first } else { &second };
            let mut open = invitations(conn, id, &key, sink);
            open.policy = CoalescePolicy::from_options(Some(ms), None).unwrap();
            bench.host.register_sub_for_batch(open, &mut subs, &commit);
        }
        bench.invite_agent("Burst");
        let at = Instant::now();
        bench
            .host
            .capture_dirty_commits(&mut subs, &mut seq, &commit, at);
        let now = at + Duration::from_millis(20);
        for (n, (conn, id, ms)) in order.into_iter().enumerate() {
            let key = (ConnId(conn), id);
            let mark = subs.active[&key].dirty.unwrap();
            assert_eq!(mark.first_dirty, at);
            assert_eq!(mark.due_at, at + Duration::from_millis(ms));
            assert_eq!(subs.next_due, Some(mark.due_at));
            bench.host.flush_due_subscriptions_at_with_budget(
                &mut subs,
                &mut seq,
                &commit,
                now,
                Duration::ZERO,
            );
            assert_eq!(subs.stats().evaluations, n as u64 + 1);
            assert_eq!(subs.stats().pushes_sent, n as u64 + 1);
            assert!(subs.active[&key].dirty.is_none());
            if n + 1 < order.len() {
                assert!(subs.has_dirty());
                assert_eq!(subs.next_flush_in(now), Some(Duration::ZERO));
            }
            let client = if conn == 1 { &mut a } else { &mut b };
            let Message::Binary(raw) = client.read().unwrap() else {
                panic!("missing update");
            };
            let frame = ClientFrame::decode(&raw).unwrap();
            assert_eq!((frame.kind.as_str(), frame.id), ("sub.data", id));
        }
        assert!(!subs.has_dirty());
        a.close(None).unwrap();
        b.close(None).unwrap();
        server_a.join().unwrap();
        server_b.join().unwrap();
    }

    #[test]
    fn connection_and_global_barriers_drain_their_entire_backlog_after_a_yield() {
        let mut bench = Bench::open();
        let (_, _, key) = bench.subscriber();
        let (mut a, first, server_a) = spawn_sink_pump();
        let (mut b, second, server_b) = spawn_sink_pump();
        let mut subs = SubBook::default();
        let mut seq = bench.host.gate.seq();
        let commit = AtomicU64::new(seq);
        for (conn, sink) in [(1, &first), (2, &second)] {
            for id in 1..=3 {
                let open = invitations(conn, id, &key, sink);
                bench.host.register_sub_for_batch(open, &mut subs, &commit);
            }
        }
        bench.invite_agent("Barrier");
        let at = Instant::now();
        bench
            .host
            .capture_dirty_commits(&mut subs, &mut seq, &commit, at);
        bench.host.flush_due_subscriptions_at_with_budget(
            &mut subs,
            &mut seq,
            &commit,
            at + Duration::from_millis(DEFAULT_COALESCE_MS),
            Duration::ZERO,
        );
        assert_eq!(subs.stats().pushes_sent, 1);
        bench
            .host
            .flush_conn_subscriptions(ConnId(1), &mut subs, &mut seq, &commit);
        assert_eq!(subs.stats().pushes_sent, 3);
        for (&(conn, _), sub) in &subs.active {
            assert_eq!(sub.dirty.is_some(), conn == ConnId(2));
        }
        bench
            .host
            .flush_all_subscriptions(&mut subs, &mut seq, &commit);
        assert_eq!(subs.stats().pushes_sent, 6);
        assert!(!subs.has_dirty());
        a.close(None).unwrap();
        b.close(None).unwrap();
        server_a.join().unwrap();
        server_b.join().unwrap();
    }

    #[test]
    fn unrelated_record_commit_neither_marks_nor_reevaluates_an_active_subscription() {
        use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
        use core_rows::memory::{Source, TABLE_RECORD};

        let mut bench = Bench::open();
        let (_, _, key) = bench.subscriber();
        let (mut client, sink, server) = spawn_sink_pump();
        let mut subs = SubBook::default();
        let mut seq = bench.host.gate.seq();
        let commit = AtomicU64::new(seq);
        let place = Place::whole_world(proofs_host::seats::id("subscriber"));
        let mut open = invitations(1, 1, &key, &sink);
        open.place = place;
        bench.host.register_sub_for_batch(open, &mut subs, &commit);
        assert!(matches!(
            subs.active[&(ConnId(1), 1)].last_sent,
            SubBody::Done { .. }
        ));
        bench.ann(
            PUT_RECORD,
            PutRecordInput {
                kind: Name::new("memory.record"),
                text: "unrelated record".into(),
                fields: Default::default(),
                source: Source::UserStated,
                level: 0,
                written_from: Vec::new(),
                origin: b"unrelated".to_vec(),
                occurred: None,
            },
        );
        let items = bench.host.gate.feed_items_since(seq);
        assert!(
            items
                .iter()
                .any(|i| i.entry.key.table == TABLE_RECORD && i.place != place)
        );
        bench
            .host
            .flush_all_subscriptions(&mut subs, &mut seq, &commit);
        assert_eq!(seq, bench.host.gate.seq());
        assert_eq!(subs.stats().dirty_marks, 0);
        assert_eq!(subs.stats().evaluations, 0);
        client.close(None).unwrap();
        server.join().unwrap();
    }

    #[test]
    fn coalesce_policy_validates_bounds_and_zero_immediate_mode() {
        assert!(
            CoalescePolicy::from_options(Some(0), None)
                .unwrap()
                .is_immediate()
        );
        assert_eq!(
            CoalescePolicy::from_options(None, None).unwrap(),
            CoalescePolicy::default()
        );
        let long = CoalescePolicy::from_options(Some(100), None).unwrap();
        assert_eq!(long.debounce, Duration::from_millis(DEFAULT_MAX_WAIT_MS));
        assert!(CoalescePolicy::from_options(Some(MAX_COALESCE_MS + 1), None).is_err());
        assert!(CoalescePolicy::from_options(None, Some(MAX_MAX_WAIT_MS + 1)).is_err());
    }
}
