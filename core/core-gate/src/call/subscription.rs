//! Zero-write read evaluation and read-dependency capture for live WebSocket subscriptions.
//!
//! A subscription evaluates a declared pure read verb for a connection's [`BoundKey`] through the
//! same admission, Grant, Sight, Readers, Settings, hook-before, body, and audience-source checks
//! as [`Gate::call_bound`], while guaranteeing **zero writes** to the Store (no receipt, no call
//! row, no read log, no Grant last-use row, no staged blob kept — even for nested `call_verb`
//! reads inside a pack body).

use super::{
    BoundKey, Flight, FromOuter, HoldStop, InnerRead, Judged, Ran, commit, hands, room_seat,
    session_evidence, to_the_hold_boxed, unstored,
};
use crate::Gate;
use crate::judge::{self, Waits};
use crate::types::{CallAnswer, CallId, CallReq, Origin, Receipt, ReceiptEnd, ReceiptId, Times};
use core_base::register::{Name, Refusal};
use core_pack_api::{Access, Callers, VerbDecl};
use core_rows::scope::Place;
use core_rows::store::RowKey;
use core_store::{FeedItem, ReadTrace};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

/// Structural, authority, visibility, lineage, check-in, and schema tables whose mutation may
/// alter authorization, key standing, room rosters, held-row visibility, lineage, check-in state,
/// Settings, or verb definitions for any subscription (including currently refused ones).
pub fn is_structural_table(table: &Name) -> bool {
    matches!(
        table.as_str(),
        "vault.act"
            | "vault.end"
            | "vault.verdict"
            | "vault.held"
            | "vault.held_wait"
            | "vault.identity"
            | "vault.signer_pins"
            | "grant.grant"
            | "grant.pass"
            | "grant.guest"
            | "grant.last_use"
            | "people.invitation"
            | "scope.room"
            | "scope.room_project"
            | "scope.thread"
            | "scope.contact"
            | "scope.house_agents"
            | "scope.room_description"
            | "scope.release"
            | "setting.value"
            | "setting.default"
            | "setting.accepted"
            | "setting.mark"
            | "setting.fit"
            | "pack.catalogue"
            | "pack.version_hash"
            | "pack.auto_landed"
            | "machine.machine"
            | "project.in_force"
            | "project.root"
            | "project.card"
            | "project.revision"
            | "memory.holders"
            | "memory.erased_by_key"
            | "memory.erase_swept"
            | "memory.archived"
            | "memory.mark"
            | "memory.goes_with_row"
            | "memory.lineage"
            | "checkin.mode_row"
            | "checkin.sudo"
            | "checkin.ask"
            | "checkin.answer_given"
            | "checkin.handover_request"
            | "gate.carry_session"
    )
}

/// Core tables whose scans are not scoped to the call's world/place (e.g. `gate.receipt` read by
/// `vault.receipts`, or `checkin.ask` read by `checkin.open_asks`).
fn is_vault_wide_table(table: &Name) -> bool {
    let s = table.as_str();
    s.starts_with("gate.")
        || s.starts_with("checkin.")
        || s.starts_with("schedule.")
        || s.starts_with("run.")
        || s.starts_with("line.")
        || s.starts_with("replica.")
        || s.starts_with("secret.")
        || s.starts_with("store.")
}

/// True when a committed row at `row_place` may fall inside or overlap a table scan executed at
/// `read_place`.
fn place_may_overlap(read_place: Option<Place>, row_place: Place) -> bool {
    let Some(read_place) = read_place else {
        return true;
    };
    let log = core_vault::log::log_place();
    read_place == log || row_place == log || read_place.stricter(&row_place).is_some()
}

/// These two indexes file each row under its kind's bytes alone. The feed carries that kind
/// even for deletes and for the removal half of a change of kind.
fn is_kind_index(name: &Name, table: &Name) -> bool {
    core_memory::read::by_kind(table).is_some_and(|index| index.name == *name)
}

fn in_range(key: &[u8], lo: &[u8], hi: Option<&[u8]>) -> bool {
    key >= lo && hi.is_none_or(|end| key < end)
}

/// Dependency footprint captured during one zero-write subscription evaluation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadDeps {
    pub place: Option<Place>,
    pub keys: BTreeSet<RowKey>,
    pub prefixes: BTreeSet<(Name, Vec<u8>)>,
    pub ranges: BTreeSet<(Name, Vec<u8>, Option<Vec<u8>>)>,
    pub indexed_ranges: BTreeSet<(Name, Vec<u8>, Option<Vec<u8>>)>,
    pub tables: BTreeSet<Name>,
    pub whole: bool,
    pub refused: bool,
}

impl ReadDeps {
    fn refused_only(place: Option<Place>) -> Self {
        Self {
            place,
            refused: true,
            ..Self::default()
        }
    }

    fn from_trace(
        trace: &Arc<Mutex<ReadTrace>>,
        place: Option<Place>,
        served: &[crate::types::ServedRow],
        read_inside: &[RowKey],
        refused: bool,
    ) -> Self {
        let mut t = trace.lock().unwrap_or_else(PoisonError::into_inner).clone();
        for row in served {
            t.note_key(&row.key);
        }
        for key in read_inside {
            t.note_key(key);
        }
        // A head lookup stands for a scan of this document. Keep the subscription
        // dependent on the operations themselves, not just the local index feed.
        let heads = core_memory::index::TABLE_DOC_HEAD;
        let documents = core_memory::shapes::TABLE_DOCUMENT;
        if t.tables.contains(&heads) {
            t.note_table(&documents);
        } else {
            let prefixes: Vec<_> = t
                .keys
                .iter()
                .filter(|key| key.table == heads)
                .filter_map(|key| core_memory::index::decode_row_key(&key.key))
                .collect();
            for entity in prefixes {
                t.note_prefix(&documents, &entity.key);
            }
        }
        // Resolve opaque indexes once, not on each feed item. A put may remove an old
        // index key that cannot be recovered even by fetching the new row.
        for (name, table) in t.index_tables {
            if !is_kind_index(&name, &table) {
                t.tables.insert(table);
            }
        }
        Self {
            place,
            keys: t.keys,
            prefixes: t.prefixes,
            ranges: t.ranges,
            indexed_ranges: t.indexed_ranges,
            tables: t.tables,
            whole: t.whole,
            refused,
        }
    }

    /// True if `item` could alter the answer of the read that produced `self`.
    pub fn matches_item(&self, item: &FeedItem) -> bool {
        let key = &item.entry.key;
        if is_structural_table(&key.table) || self.whole {
            return true;
        }
        if self.keys.contains(key) {
            return true;
        }
        if self
            .prefixes
            .iter()
            .any(|(table, prefix)| table == &key.table && key.key.starts_with(prefix))
        {
            return true;
        }
        if self
            .ranges
            .iter()
            .any(|(table, lo, hi)| table == &key.table && in_range(&key.key, lo, hi.as_deref()))
        {
            return true;
        }
        if self.indexed_ranges.iter().any(|(name, lo, hi)| {
            is_kind_index(name, &key.table)
                && in_range(item.entry.kind.as_str().as_bytes(), lo, hi.as_deref())
        }) {
            return true;
        }
        if self.tables.contains(&key.table) {
            return is_vault_wide_table(&key.table) || place_may_overlap(self.place, item.place);
        }
        false
    }

    /// True if any item in `items` could alter this read's answer.
    pub fn matches_any(&self, items: &[FeedItem]) -> bool {
        items.iter().any(|item| self.matches_item(item))
    }
}

/// Outcome of one zero-write subscription evaluation.
#[derive(Debug)]
pub enum SubscriptionEval {
    /// The read succeeded with zero writes.
    Done {
        output: Vec<u8>,
        partial: bool,
        deps: ReadDeps,
    },
    /// The caller is currently refused on this read (keep subscription open unless `disconnect`).
    Refused {
        refusal: Refusal,
        /// True when the bound key itself no longer stands (`check_bound` failed): close the wire.
        disconnect: bool,
        deps: ReadDeps,
    },
    /// The requested verb is not a subscribable pure read (write verb, logged read, CoreOnly,
    /// port-filler, or unknown verb). Deliver the refusal once and do not keep a subscription open.
    NotSubscribable(Refusal),
}

pub(super) fn is_pure_read_decl(tables: &core_pack::Tables, decl: &VerbDecl) -> bool {
    matches!(decl.access, Access::Read)
        && decl.logged_in.is_none()
        && decl.effects.is_empty()
        && decl.losses.is_empty()
        && decl.money.is_none()
        && !judge::leaves_store(tables, decl)
}

fn is_subscribable_read(tables: &core_pack::Tables, decl: &VerbDecl) -> bool {
    is_pure_read_decl(tables, decl) && decl.callers != Callers::CoreOnly && decl.fills.is_none()
}

fn has_write_side_effects(out: &super::BodyOut) -> bool {
    !out.batch.is_empty()
        || !out.bound.is_empty()
        || !out.acts.is_empty()
        || !out.outside.is_empty()
        || !out.arms.is_empty()
        || !out.work.is_empty()
        || !out.gate_ops.is_empty()
        || !matches!(out.after, hands::After::Nothing)
}

/// RAII guard restoring `Gate`'s subscription-evaluation state and unstaging any temporary blobs.
struct EvalGuard<'a> {
    gate: &'a mut Gate,
    staged_before: usize,
}

impl<'a> EvalGuard<'a> {
    fn enter(gate: &'a mut Gate, trace: Arc<Mutex<ReadTrace>>) -> Self {
        let staged_before = gate.staged_parts.len();
        gate.sub_trace = Some(trace);
        gate.read_only_eval = true;
        Self {
            gate,
            staged_before,
        }
    }
}

impl Drop for EvalGuard<'_> {
    fn drop(&mut self) {
        self.gate.sub_trace = None;
        self.gate.read_only_eval = false;
        for part in self.gate.staged_parts.split_off(self.staged_before) {
            commit::unstage_blob(self.gate, &part);
        }
    }
}

fn unstored_nested_receipt(
    gate: &Gate,
    f: &Flight,
    judged: &Judged,
    times: Times,
    partial: bool,
) -> Receipt {
    Receipt {
        id: ReceiptId::of(&[b"ws.sub.nested", &f.call.0.to_stored()]),
        call: f.call,
        verb: judged.verb.name.clone(),
        actor: judged.actor.holder(),
        for_whom: judged.for_whom,
        place: judged.input.place,
        at: times.recording,
        machine: gate.machine,
        under: Vec::new(),
        end: ReceiptEnd::Applied,
        word: None,
        changed: Vec::new(),
        acts: Vec::new(),
        outer: match &f.origin {
            Origin::Nested { outer, .. } => Some(*outer),
            _ => None,
        },
        proved: None,
        made_with: None,
        carried: None,
        cost: None,
        partial,
        versions_beside: Vec::new(),
    }
}

/// Zero-write execution of a nested `call_verb` invoked from inside a subscribed pack read body.
pub(super) fn run_nested_read_only(
    gate: &mut Gate,
    mut f: Box<Flight>,
    times: Times,
) -> CallAnswer {
    let unread_before = gate.store.unread_so_far();
    let read = gate.read_state(times);
    if !is_pure_read_decl(&read.tables, &f.row.entry.decl) {
        return unstored(Refusal::new(
            crate::words::READ_WROTE,
            format!(
                "a subscription only reads: inner call {} writes, logs, or leaves the vault",
                f.row.entry.decl.name
            ),
        ));
    }
    let staged_before = gate.staged_parts.len();
    let answer = run_nested_inner(gate, &read, &mut f, times, unread_before);
    for part in gate.staged_parts.split_off(staged_before) {
        commit::unstage_blob(gate, &part);
    }
    answer
}

fn run_nested_inner(
    gate: &mut Gate,
    read: &crate::types::ReadState,
    f: &mut Flight,
    times: Times,
    unread_before: u64,
) -> CallAnswer {
    let (judged, _notes) = match to_the_hold_boxed(gate, read, f) {
        Ok(reached) => reached,
        Err(HoldStop::Stopped((refusal, _, _))) => return unstored(refusal),
        Err(HoldStop::Shortfall(_)) => {
            return unstored(Refusal::new(
                crate::words::READ_WROTE,
                format!(
                    "a subscription only reads: inner call {} would wait for an ask",
                    f.row.entry.decl.name
                ),
            ));
        }
    };
    if matches!(judged.wait, Waits::Ask { .. }) {
        return unstored(Refusal::new(
            crate::words::READ_WROTE,
            format!(
                "a subscription only reads: inner call {} would wait for an ask",
                judged.verb.name
            ),
        ));
    }
    let out = match room_seat::run_body_guarded(gate, read, f, &judged, times) {
        Ok(Ran::Answered(out)) => out,
        Ok(Ran::WaitsOn(..)) => {
            return unstored(Refusal::new(
                crate::words::READ_WROTE,
                format!(
                    "a subscription only reads: inner call {} waited on an inner act",
                    judged.verb.name
                ),
            ));
        }
        Err(refusal) => return unstored(refusal),
    };
    if has_write_side_effects(&out) {
        return unstored(Refusal::new(
            crate::words::READ_WROTE,
            format!(
                "a subscription only reads: inner call {} attempted to write",
                judged.verb.name
            ),
        ));
    }
    if let Err(refusal) = judged.audience.bind_sources(&out.sources, times.authority) {
        return unstored(refusal);
    }
    if let Some(refusal) = read
        .snapshot
        .fault()
        .or_else(|| gate.store.unread_since(unread_before))
    {
        return unstored(refusal);
    }
    gate.read_inside = Some(InnerRead {
        served: out
            .served
            .iter()
            .map(|s| s.key.clone())
            .chain(out.read_inside.iter().cloned())
            .collect(),
        sources: out.sources.clone(),
        read_bytes: out.read_bytes,
        floor: out.floor.clone(),
        held_from_helper: out.held_from_helper,
    });
    let output = session_evidence::reconstruct_reply(gate, read, f, &judged, out.output);
    if let Some(refusal) = read
        .snapshot
        .fault()
        .or_else(|| gate.store.unread_since(unread_before))
    {
        return unstored(refusal);
    }
    CallAnswer::Done {
        output,
        receipt: unstored_nested_receipt(gate, f, &judged, times, out.partial),
    }
}

impl Gate {
    /// Evaluates one pure read verb for `bound` with **zero writes** to the Store (no receipt, no
    /// call row, no read log, no Grant last-use row) and returns the output or refusal along with
    /// the [`ReadDeps`] footprint needed to detect when a future commit may change the answer.
    pub fn eval_subscription_read(
        &mut self,
        bound: &BoundKey,
        verb: &Name,
        input: Vec<u8>,
        place: Place,
        times: Times,
    ) -> SubscriptionEval {
        let seq_before = self.seq();
        let unread_before = self.store.unread_so_far();
        if let Err(refusal) = self.serves() {
            return SubscriptionEval::Refused {
                refusal,
                disconnect: false,
                deps: ReadDeps::refused_only(Some(place)),
            };
        }

        let mut read = self.read_state(times);
        let actor = match bound.resolve_for(self, &read) {
            Ok(actor) => actor,
            Err(refusal) => {
                return SubscriptionEval::Refused {
                    refusal,
                    disconnect: true,
                    deps: ReadDeps::refused_only(None),
                };
            }
        };
        let Some(row) = read.verbs.get(verb).cloned() else {
            return SubscriptionEval::NotSubscribable(Refusal::new(
                crate::words::NO_SUCH_VERB,
                format!("no verb {verb} is in the table of verbs"),
            ));
        };
        if let Err(refusal) =
            super::callers_admit_at(&row.entry.decl, &row.owner, &Origin::Host, false, false)
        {
            return SubscriptionEval::NotSubscribable(refusal);
        }
        if !is_subscribable_read(&read.tables, &row.entry.decl) {
            return SubscriptionEval::NotSubscribable(Refusal::new(
                crate::words::READ_WROTE,
                format!("a subscription only reads: {verb} writes, logs, or leaves the vault"),
            ));
        }

        let trace = Arc::new(Mutex::new(ReadTrace::default()));
        read.snapshot.attach_trace(Arc::clone(&trace));
        let guard = EvalGuard::enter(self, trace.clone());

        let call = CallId::of(&[
            b"ws.sub",
            &bound.key().to_stored(),
            verb.as_str().as_bytes(),
            &input,
            &seq_before.to_le_bytes(),
        ]);
        let call_req = CallReq {
            call,
            verb: verb.clone(),
            input: input.clone(),
            presented: bound.handshake().1.clone(),
            for_whom: None,
            place,
        };
        let request = commit::request_digest(&call_req, &actor.holder());
        let mut flight = Flight {
            call,
            row,
            origin: Origin::Host,
            actor,
            request,
            input,
            place,
            for_whom: None,
            resumed: None,
            hold: None,
            clear: Vec::new(),
            waited: None,
            notes: Vec::new(),
            from_outer: FromOuter::default(),
            heard: None,
            hooks_floor: None,
        };

        let (judged, _notes) = match to_the_hold_boxed(guard.gate, &read, &mut flight) {
            Ok(reached) => reached,
            Err(HoldStop::Stopped((refusal, judged, _))) => {
                let resolved_place = judged.as_ref().map(|j| j.input.place).or(Some(place));
                let deps = ReadDeps::from_trace(&trace, resolved_place, &[], &[], true);
                drop(guard);
                debug_assert_eq!(self.seq(), seq_before);
                return SubscriptionEval::Refused {
                    refusal,
                    disconnect: false,
                    deps,
                };
            }
            Err(HoldStop::Shortfall(_)) => {
                let deps = ReadDeps::from_trace(&trace, Some(place), &[], &[], true);
                drop(guard);
                debug_assert_eq!(self.seq(), seq_before);
                return SubscriptionEval::Refused {
                    refusal: Refusal::new(
                        crate::words::READ_WROTE,
                        format!("a subscription only reads: {verb} would wait for an ask"),
                    ),
                    disconnect: false,
                    deps,
                };
            }
        };

        if matches!(judged.wait, Waits::Ask { .. }) {
            let deps = ReadDeps::from_trace(&trace, Some(judged.input.place), &[], &[], true);
            drop(guard);
            debug_assert_eq!(self.seq(), seq_before);
            return SubscriptionEval::Refused {
                refusal: Refusal::new(
                    crate::words::READ_WROTE,
                    format!("a subscription only reads: {verb} would wait for an ask"),
                ),
                disconnect: false,
                deps,
            };
        }

        let ran = room_seat::run_body_guarded(guard.gate, &read, &flight, &judged, times);
        let out = match ran {
            Ok(Ran::Answered(out)) => out,
            Ok(Ran::WaitsOn(..)) => {
                let deps = ReadDeps::from_trace(&trace, Some(judged.input.place), &[], &[], true);
                drop(guard);
                debug_assert_eq!(self.seq(), seq_before);
                return SubscriptionEval::Refused {
                    refusal: Refusal::new(
                        crate::words::READ_WROTE,
                        format!("a subscription only reads: {verb} waited on an inner act"),
                    ),
                    disconnect: false,
                    deps,
                };
            }
            Err(refusal) => {
                let deps = ReadDeps::from_trace(&trace, Some(judged.input.place), &[], &[], true);
                drop(guard);
                debug_assert_eq!(self.seq(), seq_before);
                return SubscriptionEval::Refused {
                    refusal,
                    disconnect: false,
                    deps,
                };
            }
        };

        if has_write_side_effects(&out) {
            let deps = ReadDeps::from_trace(
                &trace,
                Some(judged.input.place),
                &out.served,
                &out.read_inside,
                true,
            );
            drop(guard);
            debug_assert_eq!(self.seq(), seq_before);
            return SubscriptionEval::Refused {
                refusal: Refusal::new(
                    crate::words::READ_WROTE,
                    format!("a subscription only reads: {verb} attempted to write"),
                ),
                disconnect: false,
                deps,
            };
        }

        if let Err(refusal) = judged.audience.bind_sources(&out.sources, times.authority) {
            let deps = ReadDeps::from_trace(
                &trace,
                Some(judged.input.place),
                &out.served,
                &out.read_inside,
                true,
            );
            drop(guard);
            debug_assert_eq!(self.seq(), seq_before);
            return SubscriptionEval::Refused {
                refusal,
                disconnect: false,
                deps,
            };
        }

        if let Some(refusal) = read
            .snapshot
            .fault()
            .or_else(|| guard.gate.store.unread_since(unread_before))
        {
            let deps = ReadDeps::from_trace(
                &trace,
                Some(judged.input.place),
                &out.served,
                &out.read_inside,
                true,
            );
            drop(guard);
            debug_assert_eq!(self.seq(), seq_before);
            return SubscriptionEval::Refused {
                refusal,
                disconnect: false,
                deps,
            };
        }

        let output =
            session_evidence::reconstruct_reply(guard.gate, &read, &flight, &judged, out.output);
        if let Some(refusal) = read
            .snapshot
            .fault()
            .or_else(|| guard.gate.store.unread_since(unread_before))
        {
            let deps = ReadDeps::from_trace(
                &trace,
                Some(judged.input.place),
                &out.served,
                &out.read_inside,
                true,
            );
            drop(guard);
            debug_assert_eq!(self.seq(), seq_before);
            return SubscriptionEval::Refused {
                refusal,
                disconnect: false,
                deps,
            };
        }
        let deps = ReadDeps::from_trace(
            &trace,
            Some(judged.input.place),
            &out.served,
            &out.read_inside,
            false,
        );
        drop(guard);
        debug_assert_eq!(
            self.seq(),
            seq_before,
            "subscription evaluation must write nothing"
        );
        SubscriptionEval::Done {
            output,
            partial: out.partial,
            deps,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_body::part_a::memory::{
        KindSelection, PUT_RECORD, PutRecordInput, READ_BY_KIND,
    };
    use crate::core_body::part_b::vault as vault_verbs;
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::types::Ports;
    use core_base::fingerprint::{Id, Purpose};
    use core_pack_api::{
        ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome,
        HookPoint, Pin, PortDecl, PortOperation, Reach as PortReach, Version,
    };
    use core_rows::scope::Moment;
    use core_rows::store::View;
    use core_secret::Keystore;
    use core_store::FeedEntry;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    fn open_gate() -> Gate {
        Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(1_000),
        })
        .expect("gate opens")
    }

    fn bind_owner(gate: &Gate, tag: &[u8], ms: u64) -> BoundKey {
        let call = CallId::of(&[b"sub-bind", tag]);
        let presented = gate
            .present_signing_key(call, at(ms))
            .expect("owner signing key");
        gate.bind_key(call, &presented, at(ms))
            .expect("owner key binds")
    }

    #[test]
    fn subscription_identity_spans_fresh_handshakes_but_not_other_vaults() {
        let gate = open_gate();
        let first = bind_owner(&gate, b"first", 1_100);
        let second = bind_owner(&gate, b"second", 1_200);
        let other = bind_owner(&open_gate(), b"first", 1_100);
        assert_ne!(first, second);
        assert_eq!(first.eval_identity(), second.eval_identity());
        assert_ne!(first.eval_identity(), other.eval_identity());
    }

    #[test]
    fn oauth_list_tracks_even_the_first_issuer_commit_and_never_writes() {
        use crate::core_body::part_b::oauth::{APPROVE, LIST};
        let mut gate = open_gate();
        let owner = bind_owner(&gate, b"oauth", 1_100);
        let seq = gate.seq();
        let place = core_vault::log::log_place();
        let read = gate.eval_subscription_read(
            &owner,
            &LIST,
            ActInput::default().encode(),
            place,
            at(1_200),
        );
        let SubscriptionEval::Done { deps, .. } = read else {
            panic!("Owner cannot subscribe to OAuth connections: {read:?}");
        };
        let table = Name::new("mcp.oauth.ledger");
        let first = FeedItem {
            entry: FeedEntry {
                seq: seq + 1,
                key: RowKey::new(table.clone(), b"issuer".to_vec()),
                kind: table,
                deleted: false,
            },
            place,
            written: Moment(1_300),
        };
        assert!(
            deps.matches_item(&first),
            "missing ledger dependency: {deps:?}"
        );
        let write = gate.eval_subscription_read(
            &owner,
            &APPROVE,
            ActInput::default().encode(),
            place,
            at(1_400),
        );
        assert!(matches!(write, SubscriptionEval::NotSubscribable(_)));
        assert_eq!(gate.seq(), seq);
    }

    #[test]
    fn subscription_eval_writes_nothing_captures_receipt_deps_and_refuses_writes() {
        let mut gate = open_gate();
        let owner = bind_owner(&gate, b"owner", 1_100);
        let seq_before = gate.seq();
        let receipts_before = gate
            .store_snapshot()
            .scan(&crate::kinds::TABLE_RECEIPT, b"")
            .len();

        // 1. Evaluating `vault.receipts` writes zero receipts and captures `gate.receipt`.
        let ask = vault_verbs::ReceiptsAsk {
            from: Moment(0),
            to: Moment(u64::MAX),
            after: None,
        };
        let input = ActInput {
            args: postcard::to_allocvec(&ask).unwrap(),
            ..ActInput::default()
        }
        .encode();
        let eval = gate.eval_subscription_read(
            &owner,
            &vault_verbs::RECEIPTS,
            input,
            core_vault::log::log_place(),
            at(1_200),
        );
        let SubscriptionEval::Done { output, deps, .. } = eval else {
            panic!("expected Done for owner vault.receipts, got {eval:?}");
        };
        assert!(!output.is_empty());
        assert_eq!(gate.seq(), seq_before, "subscription read must not commit");
        assert_eq!(
            gate.store_snapshot()
                .scan(&crate::kinds::TABLE_RECEIPT, b"")
                .len(),
            receipts_before,
            "subscription read must write zero receipt rows"
        );
        assert!(
            deps.tables.contains(&crate::kinds::TABLE_RECEIPT),
            "vault.receipts must trace gate.receipt: {deps:?}"
        );

        // 2. Write verb is cleanly refused as NotSubscribable without writing anything.
        let write_input = ActInput {
            args: postcard::to_allocvec(&PutRecordInput {
                kind: Name::new("memory.record"),
                text: "nope".into(),
                fields: Default::default(),
                source: core_rows::memory::Source::UserStated,
                level: 0,
                written_from: Vec::new(),
                origin: b"write-sub".to_vec(),
                occurred: None,
            })
            .unwrap(),
            ..ActInput::default()
        }
        .encode();
        let write_eval = gate.eval_subscription_read(
            &owner,
            &PUT_RECORD,
            write_input,
            core_vault::log::log_place(),
            at(1_210),
        );
        assert!(
            matches!(write_eval, SubscriptionEval::NotSubscribable(ref r) if r.word == crate::words::READ_WROTE),
            "write verb must be refused as NotSubscribable: {write_eval:?}"
        );
        assert_eq!(gate.seq(), seq_before);

        // 3. `ReadDeps` matches exact key, prefix, range, table+place, and structural tables only.
        let w1 = Place::whole_world(Id::of(Purpose::new("test.sub.deps"), &[b"w1"]));
        let w2 = Place::whole_world(Id::of(Purpose::new("test.sub.deps"), &[b"w2"]));
        let mut deps = ReadDeps {
            place: Some(w1),
            ..ReadDeps::default()
        };
        deps.prefixes
            .insert((Name::new("memory.turn"), b"roomA/".to_vec()));
        deps.tables.insert(Name::new("memory.entity"));

        let item = |table: &'static str, key: &[u8], place: Place| FeedItem {
            entry: FeedEntry {
                seq: 2,
                key: RowKey::new(Name::new(table), key.to_vec()),
                kind: Name::new(table),
                deleted: false,
            },
            place,
            written: Moment(2_000),
        };
        assert!(deps.matches_item(&item("memory.turn", b"roomA/t1", w1)));
        assert!(!deps.matches_item(&item("memory.turn", b"roomB/t1", w1)));
        assert!(deps.matches_item(&item("memory.entity", b"task1", w1)));
        assert!(!deps.matches_item(&item("memory.entity", b"task2", w2)));
        assert!(deps.matches_item(&item("grant.grant", b"g1", core_vault::log::log_place())));
        assert!(!deps.matches_item(&item("grant.nonce", b"n1", core_vault::log::log_place())));

        // 4. Unknown verb returns NotSubscribable(NO_SUCH_VERB) with zero writes.
        let unknown = gate.eval_subscription_read(
            &owner,
            &Name::new("nope.missing_verb"),
            Vec::new(),
            core_vault::log::log_place(),
            at(1_220),
        );
        assert!(
            matches!(unknown, SubscriptionEval::NotSubscribable(ref r) if r.word == crate::words::NO_SUCH_VERB),
            "unknown verb must be refused as NotSubscribable: {unknown:?}"
        );
        assert_eq!(gate.seq(), seq_before);
    }

    const PACK_SUBSEC: Name = Name::new("subsec");
    const SUBSEC_PORT: Name = Name::new("subsec.port");
    const SUBSEC_PORT_OP: Name = Name::new("subsec.port.op");
    const SUBSEC_FILL_READ: Name = Name::new("subsec.fill_read");
    const SUBSEC_CORE_ONLY_READ: Name = Name::new("subsec.core_only_read");

    struct SubsecBody {
        pin: Pin,
        calls: Arc<AtomicUsize>,
    }

    impl CompiledBody for SubsecBody {
        fn pin(&self) -> Pin {
            self.pin.clone()
        }

        fn call(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(Answer {
                output: b"secret-body-ran".to_vec(),
                ..Answer::default()
            })
        }

        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    fn open_gate_with_subsec_pack() -> (Gate, Arc<AtomicUsize>) {
        let mut decl = Declaration::new(PACK_SUBSEC, Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        decl.ports_offered =
            vec![
                PortDecl::new(SUBSEC_PORT, PACK_SUBSEC, PACK_SUBSEC).with(PortOperation::new(
                    SUBSEC_PORT_OP,
                    PortReach::Inside,
                    PACK_SUBSEC,
                    PACK_SUBSEC,
                )),
            ];
        decl.ports_filled = vec![SUBSEC_PORT];
        let fill_read = VerbDecl::read(SUBSEC_FILL_READ, PACK_SUBSEC, PACK_SUBSEC)
            .filling(SUBSEC_PORT, SUBSEC_PORT_OP);
        let mut core_only_read = VerbDecl::read(SUBSEC_CORE_ONLY_READ, PACK_SUBSEC, PACK_SUBSEC);
        core_only_read.callers = Callers::CoreOnly;
        decl.verbs = vec![fill_read, core_only_read];

        let calls = Arc::new(AtomicUsize::new(0));
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(SubsecBody {
            pin: decl.pin(),
            calls: calls.clone(),
        });

        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![decl.clone()],
            bodies: vec![body],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(1_000),
        })
        .expect("gate opens");

        let install_call = CallId::of(&[b"subsec-install"]);
        let presented = gate
            .present_signing_key(install_call, at(1_010))
            .expect("owner signing key");
        let ans = gate.call(
            CallReq {
                call: install_call,
                verb: core_pack::verbs::INSTALL,
                input: ActInput {
                    args: decl.encode(),
                    ..ActInput::default()
                }
                .encode(),
                presented,
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            at(1_010),
        );
        assert!(
            matches!(ans, CallAnswer::Done { .. }),
            "pack.install must succeed: {ans:?}"
        );
        let report = gate.tick(at(1_020), crate::tick::TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        assert!(
            gate.verbs.runs_here(&PACK_SUBSEC),
            "subsec pack must be active with compiled body"
        );
        (gate, calls)
    }

    #[test]
    fn subscription_refuses_port_filler_pure_read_with_no_such_verb() {
        let (mut gate, calls) = open_gate_with_subsec_pack();
        let owner = bind_owner(&gate, b"owner-fill", 1_100);
        let seq_before = gate.seq();
        let input = ActInput::default().encode();

        // 1. A declared pure-read port-filler verb is refused with NO_SUCH_VERB and never runs.
        {
            let row = gate
                .verbs
                .get(&SUBSEC_FILL_READ)
                .expect("port-filler verb must be registered");
            assert!(row.entry.decl.fills.is_some());
            assert!(is_pure_read_decl(&gate.tables, &row.entry.decl));
            assert!(!is_subscribable_read(&gate.tables, &row.entry.decl));
        }
        let eval = gate.eval_subscription_read(
            &owner,
            &SUBSEC_FILL_READ,
            input.clone(),
            core_vault::log::log_place(),
            at(1_200),
        );
        assert!(
            matches!(eval, SubscriptionEval::NotSubscribable(ref r) if r.word == crate::words::NO_SUCH_VERB),
            "port-filler pure read must be refused with NO_SUCH_VERB: {eval:?}"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0, "body must never execute");
        assert_eq!(gate.seq(), seq_before);

        // 2. Even when `decl.fills.is_some()` with `decl.callers != Callers::CoreOnly`, both
        //    `is_subscribable_read` and `eval_subscription_read` refuse it with NO_SUCH_VERB
        //    and never execute its body.
        let mut tables = (*gate.tables).clone();
        let mut reg = core_base::register::RegisterBuilder::new(tables.verbs.list());
        for declared in tables.verbs.iter() {
            let mut entry = declared.what.clone();
            if declared.name == SUBSEC_FILL_READ {
                entry.decl.callers = Callers::HoldersOfPower;
            }
            reg.declare(&declared.owner, declared.name.clone(), entry)
                .expect("rebuild verb register");
        }
        tables.verbs = reg.close();
        let tables = Arc::new(tables);
        let verbs = crate::verbs::build_verb_table(
            &tables,
            &crate::core_body::all(),
            &gate.bodies,
            &gate.store.snapshot(),
        )
        .expect("rebuild verb table");
        gate.tables = tables;
        gate.verbs = Arc::new(verbs);

        {
            let row = gate
                .verbs
                .get(&SUBSEC_FILL_READ)
                .expect("port-filler verb must remain registered");
            assert!(row.entry.decl.fills.is_some());
            assert_ne!(row.entry.decl.callers, Callers::CoreOnly);
            assert!(is_pure_read_decl(&gate.tables, &row.entry.decl));
            assert!(!is_subscribable_read(&gate.tables, &row.entry.decl));
        }
        let eval_non_core = gate.eval_subscription_read(
            &owner,
            &SUBSEC_FILL_READ,
            input,
            core_vault::log::log_place(),
            at(1_210),
        );
        assert!(
            matches!(eval_non_core, SubscriptionEval::NotSubscribable(ref r) if r.word == crate::words::NO_SUCH_VERB),
            "port-filler pure read with callers != CoreOnly must be refused with NO_SUCH_VERB: {eval_non_core:?}"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0, "body must never execute");
        assert_eq!(gate.seq(), seq_before);
    }

    #[test]
    fn subscription_refuses_core_only_read_with_no_such_verb() {
        let (mut gate, calls) = open_gate_with_subsec_pack();
        let owner = bind_owner(&gate, b"owner-core-only", 1_100);
        let seq_before = gate.seq();

        let expected_word = {
            let row = gate
                .verbs
                .get(&SUBSEC_CORE_ONLY_READ)
                .expect("core-only read verb must be registered");
            assert_eq!(row.entry.decl.callers, Callers::CoreOnly);
            assert!(row.entry.decl.fills.is_none());
            assert!(is_pure_read_decl(&gate.tables, &row.entry.decl));
            assert!(!is_subscribable_read(&gate.tables, &row.entry.decl));
            super::super::callers_admit_at(&row.entry.decl, &row.owner, &Origin::Host, false, false)
                .expect_err("Origin::Host must refuse CoreOnly verb")
                .word
        };
        assert_eq!(expected_word, crate::words::NO_SUCH_VERB);

        let eval = gate.eval_subscription_read(
            &owner,
            &SUBSEC_CORE_ONLY_READ,
            ActInput::default().encode(),
            core_vault::log::log_place(),
            at(1_200),
        );
        assert!(
            matches!(eval, SubscriptionEval::NotSubscribable(ref r) if r.word == expected_word && r.word != crate::words::READ_WROTE),
            "CoreOnly read must be refused with NO_SUCH_VERB (not READ_WROTE): {eval:?}"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0, "body must never execute");
        assert_eq!(gate.seq(), seq_before);
    }

    #[test]
    fn structural_tables_cover_grant_last_use_scope_release_lineage_and_checkin() {
        let added = [
            "grant.last_use",
            "scope.release",
            "memory.lineage",
            "checkin.ask",
            "checkin.answer_given",
            "checkin.handover_request",
        ];
        let w1 = Place::whole_world(Id::of(Purpose::new("test.sub.structural"), &[b"w1"]));
        let w2 = Place::whole_world(Id::of(Purpose::new("test.sub.structural"), &[b"w2"]));
        let mut deps = ReadDeps {
            place: Some(w1),
            whole: false,
            ..ReadDeps::default()
        };
        deps.tables.insert(Name::new("memory.entity"));
        deps.keys.insert(RowKey::new(
            Name::new("memory.entity"),
            b"unrelated".to_vec(),
        ));
        assert!(!deps.whole);

        let unrelated = FeedItem {
            entry: FeedEntry {
                seq: 1,
                key: RowKey::new(Name::new("memory.entity"), b"other".to_vec()),
                kind: Name::new("memory.entity"),
                deleted: false,
            },
            place: w2,
            written: Moment(2_000),
        };
        assert!(!deps.matches_item(&unrelated));

        for table in added {
            let name = Name::new(table);
            assert!(
                is_structural_table(&name),
                "is_structural_table must return true for {table}"
            );
            let item = FeedItem {
                entry: FeedEntry {
                    seq: 2,
                    key: RowKey::new(name.clone(), b"row-1".to_vec()),
                    kind: name,
                    deleted: false,
                },
                place: w2,
                written: Moment(2_100),
            };
            assert!(
                deps.matches_item(&item),
                "ReadDeps::matches_item must match structural table {table} even with whole == false and unrelated place/tables"
            );
        }
    }

    #[test]
    fn eval_subscription_read_refuses_when_snapshot_faults() {
        let dir = tempfile::tempdir().expect("temp dir");
        let vault_dir = dir.path().join("vault");
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(vault_dir.clone()),
            keystore: Keystore::in_memory(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(1_000),
        })
        .expect("disk-backed gate opens");
        gate.writer.handle.hold_pages_under(Some(0));
        gate.writer.handle.compact().expect("initial compact");

        let owner = bind_owner(&gate, b"owner-fault", 1_100);
        let home = Place::whole_world(Id::of(Purpose::new("test.sub.fault"), &[b"home"]));
        let put_call = CallId::of(&[b"sub-fault-put"]);
        let presented = gate
            .present_signing_key(put_call, at(1_150))
            .expect("owner signing key");
        let put_input = ActInput {
            place: Some(home),
            args: postcard::to_allocvec(&PutRecordInput {
                kind: Name::new("memory.record"),
                text: "backed by flushed page".into(),
                fields: Default::default(),
                source: core_rows::memory::Source::UserStated,
                level: 0,
                written_from: Vec::new(),
                origin: b"sub-fault-record".to_vec(),
                occurred: None,
            })
            .unwrap(),
            ..ActInput::default()
        }
        .encode();
        let put_ans = gate.call(
            CallReq {
                call: put_call,
                verb: PUT_RECORD,
                input: put_input,
                presented,
                for_whom: None,
                place: home,
            },
            at(1_150),
        );
        assert!(
            matches!(put_ans, CallAnswer::Done { .. }),
            "put_record must succeed: {put_ans:?}"
        );

        let page_files = |dir: &std::path::Path| -> BTreeSet<String> {
            std::fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .filter(|name| name.starts_with("oneiron.pages."))
                .collect()
        };
        let before_files = page_files(&vault_dir);
        gate.writer.handle.compact().expect("delta compact");
        let after_files = page_files(&vault_dir);
        let added_files: Vec<String> = after_files.difference(&before_files).cloned().collect();
        assert!(
            !added_files.is_empty(),
            "compacting PUT_RECORD must write at least one new page file"
        );

        let receipts_input = ActInput {
            args: postcard::to_allocvec(&vault_verbs::ReceiptsAsk {
                from: Moment(0),
                to: Moment(u64::MAX),
                after: None,
            })
            .unwrap(),
            ..ActInput::default()
        }
        .encode();
        let records_input = ActInput {
            args: postcard::to_allocvec(&KindSelection {
                kind: Name::new("memory.record"),
                limit: 0,
            })
            .unwrap(),
            ..ActInput::default()
        }
        .encode();

        let healthy_receipts = gate.eval_subscription_read(
            &owner,
            &vault_verbs::RECEIPTS,
            receipts_input.clone(),
            core_vault::log::log_place(),
            at(1_200),
        );
        assert!(
            matches!(healthy_receipts, SubscriptionEval::Done { .. }),
            "vault.receipts subscription must succeed before page damage: {healthy_receipts:?}"
        );
        let healthy_records = gate.eval_subscription_read(
            &owner,
            &READ_BY_KIND,
            records_input.clone(),
            core_vault::log::log_place(),
            at(1_205),
        );
        assert!(
            matches!(healthy_records, SubscriptionEval::Done { .. }),
            "memory.read_by_kind subscription must succeed before page damage: {healthy_records:?}"
        );

        // Corrupt every page payload byte in the flushed delta page file(s) while leaving front,
        // head, and index intact so the open file stays valid and reads fault with `store.damaged`.
        for file in &added_files {
            let path = vault_dir.join(file);
            let mut bytes = std::fs::read(&path).unwrap();
            let head_len = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize;
            let index_at = u64::from_le_bytes(bytes[28..36].try_into().unwrap()) as usize;
            let start = 44 + head_len;
            assert!(
                index_at > start,
                "page file must hold at least one page byte"
            );
            for b in &mut bytes[start..index_at] {
                *b ^= 0x55;
            }
            std::fs::write(&path, &bytes).unwrap();
        }

        let seq_before = gate.seq();
        for (label, verb, input, ms) in [
            (
                "vault.receipts",
                &vault_verbs::RECEIPTS,
                receipts_input,
                1_210,
            ),
            ("memory.read_by_kind", &READ_BY_KIND, records_input, 1_220),
        ] {
            let eval = gate.eval_subscription_read(
                &owner,
                verb,
                input,
                core_vault::log::log_place(),
                at(ms),
            );
            let SubscriptionEval::Refused {
                refusal,
                disconnect,
                deps,
            } = eval
            else {
                panic!("{label} must refuse on faulted snapshot, never return Done: {eval:?}");
            };
            assert!(
                !disconnect,
                "{label} snapshot fault must not disconnect the bound key"
            );
            assert_eq!(
                refusal.word,
                core_rows::store::words::DAMAGED,
                "{label} must surface store.damaged refusal: {refusal:?}"
            );
            assert!(deps.refused, "{label} refused eval must mark deps.refused");
            assert_eq!(
                gate.seq(),
                seq_before,
                "{label} faulted subscription read must write nothing"
            );
        }
    }
}
