//! Live WebSocket subscriptions in the door's main loop.
//!
//! Tracks active read subscriptions across all admitted WebSocket connections, evaluates them
//! with zero writes through [`core_gate::Gate::eval_subscription_read`], formats `sub.data`
//! replies matching `rpc.response` with the one extra top-level `"commit"` member, deduplicates
//! identical re-evaluated answers, and pushes updates into each connection's single ordered
//! [`ws::Sink`] before the committing call's `rpc.response` leaves.

use super::refused_call_for_declared;
use crate::Host;
use crate::ws;
use core_base::register::Name;
use core_gate::call::{BoundKey, ReadDeps, SubscriptionEval};
use core_rows::scope::Place;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};

/// What the loop's trace calls subscription open/close events.
pub(super) const METHOD_OPEN: &str = "sub.open";
pub(super) const METHOD_CLOSE: &str = "sub.close";

/// Opaque per-host identifier for one admitted WebSocket connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct ConnId(pub(super) u64);

/// JSON-RPC error tuple matching `ws_rpc::NotDone`.
pub(super) type NotDone = (i64, String, Option<Value>);

/// A validated `sub.open` request ready for the door's main loop.
pub(super) struct SubOpen {
    pub(super) conn: ConnId,
    pub(super) id: u64,
    pub(super) generation: u64,
    pub(super) key: BoundKey,
    pub(super) verb: Name,
    pub(super) args: Vec<u8>,
    pub(super) place: Place,
    pub(super) sink: ws::Sink,
}

impl SubOpen {
    pub(super) fn verb(&self) -> &Name {
        &self.verb
    }
}

/// A `sub.close` request handed to the door's main loop.
#[derive(Clone, Copy, Debug)]
pub(super) struct SubClose {
    pub(super) conn: ConnId,
    pub(super) id: u64,
    pub(super) generation: u64,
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

struct ActiveSub {
    generation: u64,
    key: BoundKey,
    verb: Name,
    args: Vec<u8>,
    place: Place,
    sink: ws::Sink,
    deps: ReadDeps,
    last_sent: SubBody,
}

/// All live WebSocket subscriptions currently registered with the serving door loop.
#[derive(Default)]
pub(super) struct SubBook {
    active: BTreeMap<(ConnId, u64), ActiveSub>,
}

impl SubBook {
    pub(super) fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    pub(super) fn remove_sub(&mut self, close: SubClose) {
        if let Some(existing) = self.active.get(&(close.conn, close.id))
            && existing.generation == close.generation
        {
            self.active.remove(&(close.conn, close.id));
        }
    }

    pub(super) fn remove_conn(&mut self, conn: ConnId) {
        self.active.retain(|(c, _), _| *c != conn);
    }
}

/// Formats one `sub.data` reply line: exact JSON-RPC 2.0 reply object matching `rpc.response`
/// with one extra top-level `"commit": N` member and a trailing LF.
pub(super) fn sub_line(answered: Result<Value, NotDone>, commit: u64) -> String {
    let id = Value::from(1);
    let obj = match answered {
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
    };
    let mut line = obj.to_string();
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

    fn render_sub_body(&self, verb: &Name, body: &SubBody, commit: u64) -> Vec<u8> {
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
                map.insert("output_raw".into(), core_base::hex::encode(output).into());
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

    /// Handles one `sub.open` on the door loop: evaluates with zero writes, delivers the initial
    /// `sub.data` snapshot (or refusal), and registers the subscription if it stays open.
    pub(super) fn answer_sub_open(
        &mut self,
        open: SubOpen,
        subs: &mut SubBook,
        subs_seq: &mut u64,
        commit_seq: &AtomicU64,
    ) {
        if self.gate.seq() != *subs_seq {
            self.notify_subscriptions(subs, subs_seq, commit_seq);
        }
        if !open.sink.is_open() {
            subs.remove_conn(open.conn);
            return;
        }
        let outcome = self.eval_sub_body(&open.key, &open.verb, &open.args, open.place);
        let commit = self.gate.seq();
        commit_seq.store(commit, Ordering::Relaxed);
        let bytes = self.render_sub_body(&open.verb, &outcome.body, commit);
        if outcome.disconnect {
            let _ = open
                .sink
                .push_sub(open.id, open.generation, bytes, false, true);
            subs.remove_conn(open.conn);
            return;
        }
        if open
            .sink
            .push_sub(open.id, open.generation, bytes, outcome.keep_open, false)
            .is_err()
        {
            subs.remove_conn(open.conn);
            return;
        }
        if outcome.keep_open {
            subs.active.insert(
                (open.conn, open.id),
                ActiveSub {
                    generation: open.generation,
                    key: open.key,
                    verb: open.verb,
                    args: open.args,
                    place: open.place,
                    sink: open.sink,
                    deps: outcome.deps,
                    last_sent: outcome.body,
                },
            );
        }
    }

    /// Re-evaluates all subscriptions whose dependencies intersect commits since `subs_seq` and
    /// pushes changed `sub.data` answers into their connections' outbound queues.
    ///
    /// Must run BEFORE replying to the committing call so causal ordering holds on the committing
    /// connection (`sub.data` leaves before `rpc.response`).
    pub(super) fn notify_subscriptions(
        &mut self,
        subs: &mut SubBook,
        subs_seq: &mut u64,
        commit_seq: &AtomicU64,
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
        let mut to_remove = Vec::new();
        let candidates: Vec<(ConnId, u64)> = subs
            .active
            .iter()
            .filter_map(|(&(conn, sub_id), sub)| {
                if !sub.sink.is_open() {
                    dead_conns.insert(conn);
                    return None;
                }
                (pruned || sub.deps.matches_any(&items)).then_some((conn, sub_id))
            })
            .collect();

        // Deduplicate read-only subscription evaluations at this single commit across identical
        // `(eval_identity, verb, args, place)` subscriptions, and cache rendered `sub.data` JSON
        // bytes across any subscribers (even distinct keys) receiving the exact same `Done` body.
        let mut eval_cache: HashMap<_, (EvalOutcome, u64)> = HashMap::new();
        let mut rendered_done: HashMap<(Name, Vec<u8>, bool, u64), Vec<u8>> = HashMap::new();

        for (conn, sub_id) in candidates {
            if dead_conns.contains(&conn) {
                continue;
            }
            let Some((generation, key, verb, args, place, sink)) =
                subs.active.get(&(conn, sub_id)).map(|s| {
                    (
                        s.generation,
                        s.key.clone(),
                        s.verb.clone(),
                        s.args.clone(),
                        s.place,
                        s.sink.clone(),
                    )
                })
            else {
                continue;
            };
            let eval_key = (key.eval_identity(), verb.clone(), args.clone(), place);
            let (outcome, commit) = match eval_cache.get(&eval_key) {
                Some(cached) => cached.clone(),
                None => {
                    let outcome = self.eval_sub_body(&key, &verb, &args, place);
                    let commit = self.gate.seq();
                    eval_cache.insert(eval_key, (outcome.clone(), commit));
                    (outcome, commit)
                }
            };
            let render = |body: &SubBody,
                          rendered_done: &mut HashMap<(Name, Vec<u8>, bool, u64), Vec<u8>>|
             -> Vec<u8> {
                if let SubBody::Done { output, partial } = body {
                    let render_key = (verb.clone(), output.clone(), *partial, commit);
                    if let Some(cached) = rendered_done.get(&render_key) {
                        return cached.clone();
                    }
                    let bytes = self.render_sub_body(&verb, body, commit);
                    rendered_done.insert(render_key, bytes.clone());
                    bytes
                } else {
                    self.render_sub_body(&verb, body, commit)
                }
            };
            if outcome.disconnect {
                let bytes = render(&outcome.body, &mut rendered_done);
                let _ = sink.push_sub(sub_id, generation, bytes, false, true);
                dead_conns.insert(conn);
                continue;
            }
            let Some(sub) = subs.active.get_mut(&(conn, sub_id)) else {
                continue;
            };
            sub.deps = outcome.deps;
            if !outcome.keep_open {
                let bytes = render(&outcome.body, &mut rendered_done);
                let _ = sink.push_sub(sub_id, generation, bytes, false, false);
                to_remove.push((conn, sub_id));
                continue;
            }
            if outcome.body == sub.last_sent {
                continue;
            }
            sub.last_sent = outcome.body;
            let bytes = render(&sub.last_sent, &mut rendered_done);
            if sink
                .push_sub(sub_id, generation, bytes, true, false)
                .is_err()
            {
                dead_conns.insert(conn);
            }
        }

        for key in to_remove {
            subs.active.remove(&key);
        }
        for conn in dead_conns {
            subs.remove_conn(conn);
        }
    }
}
