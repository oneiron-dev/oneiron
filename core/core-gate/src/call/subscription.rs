//! Zero-write read evaluation and read-dependency capture for live WebSocket subscriptions.
//!
//! A subscription evaluates a declared pure read verb for a connection's [`BoundKey`] through the
//! same admission, Grant, Sight, Readers, Settings, hook-before, body, and audience-source checks
//! as [`Gate::call_bound`], while guaranteeing **zero writes** to the Store (no receipt, no call
//! row, no read log, no Grant last-use row, no staged blob kept — even for nested `call_verb`
//! reads inside a pack body).

use super::{
    BodyOut, BoundKey, Flight, FromOuter, HoldStop, Judged, Ran, commit, hands, room_seat,
    session_evidence, to_the_hold_boxed, unstored,
};
use crate::Gate;
use crate::judge::{self, Waits};
use crate::types::{
    CallAnswer, CallId, CallReq, Origin, ReadState, Receipt, ReceiptEnd, ReceiptId, Times,
};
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
    let answer = match ReadPath::Nested.run(gate, &read, &mut f) {
        Err((refusal, _)) => unstored(refusal),
        Ok((judged, mut out)) => {
            match ReadPath::Nested.reply(gate, &read, &f, &judged, &mut out, unread_before) {
                Ok(output) => CallAnswer::Done {
                    output,
                    receipt: unstored_nested_receipt(gate, &f, &judged, times, out.partial),
                },
                Err(refusal) => unstored(refusal),
            }
        }
    };
    for part in gate.staged_parts.split_off(staged_before) {
        commit::unstage_blob(gate, &part);
    }
    answer
}

enum ReadPath<'a> {
    Subscriber(&'a Name),
    Nested,
}

impl ReadPath<'_> {
    fn violation(&self, verb: &Name, why: &str) -> Refusal {
        let message = match self {
            Self::Subscriber(name) => format!("a subscription only reads: {name} {why}"),
            Self::Nested => format!("a subscription only reads: inner call {verb} {why}"),
        };
        Refusal::new(crate::words::READ_WROTE, message)
    }

    // Refusals before a body answers still depend on the place resolved by judgement.
    fn run(
        &self,
        gate: &mut Gate,
        read: &ReadState,
        f: &mut Flight,
    ) -> Result<(Box<Judged>, BodyOut), (Refusal, Place)> {
        let place = f.place;
        let (judged, _notes) = match to_the_hold_boxed(gate, read, f) {
            Ok(reached) => reached,
            Err(HoldStop::Stopped((refusal, judged, _))) => {
                return Err((refusal, judged.as_ref().map_or(place, |j| j.input.place)));
            }
            Err(HoldStop::Shortfall(_)) => {
                return Err((
                    self.violation(&f.row.entry.decl.name, "would wait for an ask"),
                    place,
                ));
            }
        };
        let place = judged.input.place;
        let blocked = |why| (self.violation(&judged.verb.name, why), place);
        if matches!(judged.wait, Waits::Ask { .. }) {
            return Err(blocked("would wait for an ask"));
        }
        match room_seat::run_body_guarded(gate, read, f, &judged, read.times) {
            Ok(Ran::Answered(out)) => Ok((judged, out)),
            Ok(Ran::WaitsOn(..)) => Err(blocked("waited on an inner act")),
            Err(refusal) => Err((refusal, place)),
        }
    }

    fn reply(
        &self,
        gate: &mut Gate,
        read: &ReadState,
        f: &Flight,
        judged: &Judged,
        out: &mut BodyOut,
        unread_before: u64,
    ) -> Result<Vec<u8>, Refusal> {
        if has_write_side_effects(out) {
            return Err(self.violation(&judged.verb.name, "attempted to write"));
        }
        judged
            .audience
            .bind_sources(&out.sources, read.times.authority)?;
        let fault = |gate: &Gate| {
            read.snapshot
                .fault()
                .or_else(|| gate.store.unread_since(unread_before))
        };
        if let Some(refusal) = fault(gate) {
            return Err(refusal);
        }
        if matches!(self, Self::Nested) {
            gate.read_inside = Some(out.inner_read());
        }
        let output = session_evidence::reconstruct_reply(
            gate,
            read,
            f,
            judged,
            std::mem::take(&mut out.output),
        );
        // Reconstructing a reply can itself need a page that was unavailable.
        if let Some(refusal) = fault(gate) {
            return Err(refusal);
        }
        Ok(output)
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
        let actor = match bound.resolve_for(&read, self.boot) {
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
            input,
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
            input: call_req.input,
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

        let path = ReadPath::Subscriber(verb);
        let (answer, deps) = match path.run(guard.gate, &read, &mut flight) {
            Err((refusal, place)) => (
                Err(refusal),
                ReadDeps::from_trace(&trace, Some(place), &[], &[], true),
            ),
            Ok((judged, mut out)) => {
                let answer =
                    path.reply(guard.gate, &read, &flight, &judged, &mut out, unread_before);
                let deps = ReadDeps::from_trace(
                    &trace,
                    Some(judged.input.place),
                    &out.served,
                    &out.read_inside,
                    answer.is_err(),
                );
                (answer.map(|output| (output, out.partial)), deps)
            }
        };
        drop(guard);
        debug_assert_eq!(
            self.seq(),
            seq_before,
            "subscription evaluation must write nothing"
        );
        match answer {
            Ok((output, partial)) => SubscriptionEval::Done {
                output,
                partial,
                deps,
            },
            Err(refusal) => SubscriptionEval::Refused {
                refusal,
                disconnect: false,
                deps,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::{
        connection::tests::open_bench as open_gate,
        tests::{
            at, done,
            rooted::{Caller, Vault, open_args},
        },
    };
    use crate::core_body::part_a::memory::{
        KindSelection, PUT_RECORD, PutRecordInput, READ_BY_KIND,
    };
    use crate::core_body::part_b::vault as vault_verbs;
    use crate::open::{OpenArgs, StoreAt, vault_place};
    use crate::walk::verbs::verbs;
    use core_base::fingerprint::{Id, Purpose};
    use core_pack_api::{
        ActInput, Answer, BodyForm, Declaration, PortDecl, PortOperation, Reach as PortReach,
        Version,
    };
    use core_rows::scope::Moment;
    use core_rows::store::View;
    use core_store::FeedEntry;
    use proofs_host::openings::{at as frame_at, plain};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn evaluate(
        gate: &mut Gate,
        owner: &BoundKey,
        verb: &Name,
        input: Vec<u8>,
        ms: u64,
    ) -> SubscriptionEval {
        let before = gate.seq();
        let result = gate.eval_subscription_read(owner, verb, input, vault_place(), at(ms));
        assert_eq!(
            gate.seq(),
            before,
            "subscription to {verb} committed a write"
        );
        result
    }

    fn receipts() -> Vec<u8> {
        plain(&vault_verbs::ReceiptsAsk {
            from: Moment(0),
            to: Moment(u64::MAX),
            after: None,
        })
        .encode()
    }

    fn record(text: &str, origin: &[u8]) -> PutRecordInput {
        PutRecordInput {
            kind: Name::new("memory.record"),
            text: text.into(),
            fields: Default::default(),
            source: core_rows::memory::Source::UserStated,
            level: 0,
            written_from: vec![],
            origin: origin.to_vec(),
            occurred: None,
        }
    }

    fn feed_item(table: &'static str, key: &[u8], place: Place, seq: u64) -> FeedItem {
        let name = Name::new(table);
        FeedItem {
            entry: FeedEntry {
                seq,
                key: RowKey::new(name.clone(), key.to_vec()),
                kind: name,
                deleted: false,
            },
            place,
            written: Moment(2_000),
        }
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
        let empty = ActInput::default().encode();
        let read = evaluate(&mut gate, &owner, &LIST, empty.clone(), 1_200);
        let SubscriptionEval::Done { deps, .. } = read else {
            panic!("OAuth list: {read:?}")
        };
        let first = feed_item("mcp.oauth.ledger", b"issuer", vault_place(), gate.seq() + 1);
        assert!(
            deps.matches_item(&first),
            "missing ledger dependency: {deps:?}"
        );
        let write = evaluate(&mut gate, &owner, &APPROVE, empty, 1_400);
        assert!(matches!(write, SubscriptionEval::NotSubscribable(_)));
    }

    #[test]
    fn subscription_eval_writes_nothing_captures_receipt_deps_and_refuses_writes() {
        use crate::kinds::TABLE_RECEIPT;
        let mut gate = open_gate();
        let owner = bind_owner(&gate, b"owner", 1_100);
        let rows = |gate: &Gate| gate.store_snapshot().scan(&TABLE_RECEIPT, b"").len();
        let before = rows(&gate);
        let eval = evaluate(&mut gate, &owner, &vault_verbs::RECEIPTS, receipts(), 1_200);
        let SubscriptionEval::Done { output, deps, .. } = eval else {
            panic!("vault.receipts: {eval:?}")
        };
        assert!(!output.is_empty());
        assert_eq!(rows(&gate), before);
        assert!(deps.tables.contains(&TABLE_RECEIPT));
        for (verb, input, ms, word) in [
            (
                PUT_RECORD,
                plain(&record("nope", b"write-sub")).encode(),
                1_210,
                crate::words::READ_WROTE,
            ),
            (
                Name::new("nope.missing_verb"),
                vec![],
                1_220,
                crate::words::NO_SUCH_VERB,
            ),
        ] {
            let result = evaluate(&mut gate, &owner, &verb, input, ms);
            let SubscriptionEval::NotSubscribable(r) = result else {
                panic!("{verb}: {result:?}")
            };
            assert_eq!(r.word, word);
            assert_eq!(rows(&gate), before);
        }
    }

    const PACK_SUBSEC: Name = Name::new("subsec");
    const SUBSEC_PORT: Name = Name::new("subsec.port");
    const SUBSEC_PORT_OP: Name = Name::new("subsec.port.op");
    const SUBSEC_FILL_READ: Name = Name::new("subsec.fill_read");
    const SUBSEC_CORE_ONLY_READ: Name = Name::new("subsec.core_only_read");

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
        let counter = calls.clone();
        let body = verbs(decl.pin(), move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(Answer {
                output: b"secret-body-ran".to_vec(),
                ..Answer::default()
            })
        });
        let gate = Vault::installed(open_args(vec![decl], vec![Arc::new(body)])).gate;
        assert!(
            gate.verbs.runs_here(&PACK_SUBSEC),
            "subsec pack must be active with compiled body"
        );
        (gate, calls)
    }

    #[test]
    fn subscription_rejects_core_only_and_port_filler_reads_before_execution() {
        let (mut gate, calls) = open_gate_with_subsec_pack();
        let owner = bind_owner(&gate, b"owner-fill", 1_100);
        let check = |gate: &mut Gate, verb: &Name, fills: bool, ms: u64| {
            let row = gate.verbs.get(verb).expect("registered read");
            let decl = &row.entry.decl;
            assert_eq!(decl.fills.is_some(), fills);
            assert!(is_pure_read_decl(&gate.tables, decl));
            assert!(!is_subscribable_read(&gate.tables, decl));
            if !fills {
                assert_eq!(decl.callers, Callers::CoreOnly);
                let refusal =
                    super::super::callers_admit_at(decl, &row.owner, &Origin::Host, false, false)
                        .expect_err("core only");
                assert_eq!(refusal.word, crate::words::NO_SUCH_VERB);
            }
            let result = evaluate(gate, &owner, verb, ActInput::default().encode(), ms);
            let SubscriptionEval::NotSubscribable(r) = result else {
                panic!("{verb}: {result:?}")
            };
            assert_eq!(r.word, crate::words::NO_SUCH_VERB);
            assert_eq!(calls.load(Ordering::SeqCst), 0, "{verb} body ran");
        };
        check(&mut gate, &SUBSEC_CORE_ONLY_READ, false, 1_190);
        check(&mut gate, &SUBSEC_FILL_READ, true, 1_200);

        // A filler remains unavailable even with regular callers.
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

        assert_eq!(
            gate.verbs
                .get(&SUBSEC_FILL_READ)
                .unwrap()
                .entry
                .decl
                .callers,
            Callers::HoldersOfPower
        );
        check(&mut gate, &SUBSEC_FILL_READ, true, 1_210);
    }

    #[test]
    fn structural_tables_cover_grant_last_use_scope_release_lineage_and_checkin() {
        let world =
            |name: &[u8]| Place::whole_world(Id::of(Purpose::new("test.sub.deps"), &[name]));
        let (w1, w2) = (world(b"w1"), world(b"w2"));
        let mut deps = ReadDeps {
            place: Some(w1),
            ..ReadDeps::default()
        };
        deps.prefixes
            .insert((Name::new("memory.turn"), b"roomA/".to_vec()));
        deps.tables.insert(Name::new("memory.entity"));
        deps.keys.insert(RowKey::new(
            Name::new("memory.entity"),
            b"unrelated".to_vec(),
        ));
        let matches =
            |table, key: &[u8], place| deps.matches_item(&feed_item(table, key, place, 2));
        assert!(matches("memory.turn", b"roomA/t1", w1));
        assert!(!matches("memory.turn", b"roomB/t1", w1));
        assert!(matches("memory.entity", b"task1", w1));
        assert!(!matches("memory.entity", b"task2", w2));
        assert!(!matches("memory.entity", b"other", w2));
        assert!(matches("grant.grant", b"g1", vault_place()));
        assert!(!matches("grant.nonce", b"n1", vault_place()));
        for table in [
            "grant.last_use",
            "scope.release",
            "memory.lineage",
            "checkin.ask",
            "checkin.answer_given",
            "checkin.handover_request",
        ] {
            assert!(is_structural_table(&Name::new(table)), "{table}");
            assert!(
                matches(table, b"row-1", w2),
                "{table} must invalidate across worlds"
            );
        }
    }

    #[test]
    fn eval_subscription_read_refuses_when_snapshot_faults() {
        let dir = tempfile::tempdir().expect("temp dir");
        let vault_dir = dir.path().join("vault");
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::Folder(vault_dir.clone()),
            ..open_args(vec![], vec![])
        })
        .expect("disk-backed gate opens");
        gate.writer.handle.hold_pages_under(Some(0));
        gate.writer.handle.compact().expect("initial compact");

        let owner = bind_owner(&gate, b"owner-fault", 1_100);
        let home = Place::whole_world(Id::of(Purpose::new("test.sub.fault"), &[b"home"]));
        let t = at(1_150);
        let input = frame_at(home, &record("backed by flushed page", b"sub-fault-record")).encode();
        let mut req =
            Caller::Owner.request(&gate, CallId::of(&[b"sub-fault-put"]), PUT_RECORD, input, t);
        req.place = home;
        done(gate.call(req, t));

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

        let selection = KindSelection {
            kind: Name::new("memory.record"),
            limit: 0,
        };
        let cases = [
            (vault_verbs::RECEIPTS, receipts(), 1_200, 1_210),
            (READ_BY_KIND, plain(&selection).encode(), 1_205, 1_220),
        ];
        for (verb, input, ms, _) in &cases {
            let result = evaluate(&mut gate, &owner, verb, input.clone(), *ms);
            assert!(
                matches!(result, SubscriptionEval::Done { .. }),
                "{verb}: {result:?}"
            );
        }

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

        for (verb, input, _, ms) in cases {
            let result = evaluate(&mut gate, &owner, &verb, input, ms);
            let SubscriptionEval::Refused {
                refusal,
                disconnect,
                deps,
            } = result
            else {
                panic!("{verb}: {result:?}")
            };
            assert!(!disconnect, "{verb} disconnected a valid key");
            assert_eq!(refusal.word, core_rows::store::words::DAMAGED);
            assert!(
                deps.refused,
                "{verb} omitted the refusal from its dependencies"
            );
        }
    }
}
