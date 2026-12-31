//! On-demand read fetch, opened-item follow tracking, and search forwarding for shallow machines
//! (`oneiron-arch-0023b:518,538`).
//!
//! Security contract:
//! - Caller identity (`Challenge` + `Presented`) is verified cryptographically on BOTH the shallow
//!   machine AND the serving peer (`judge::prove_actor` + `judge_flight` + `NarrowedView`).
//! - Only `Access::Read` verbs without side effects (`logged_in.is_none()`, not `CoreOnly`) may be
//!   served over `serve_peer_read`.
//! - The requesting machine must be in the vault and its `machine.hold` Grant (`Carriage`) must
//!   admit the requested place and every shipped row's place.
//! - Only rows that passed the serving peer's `NarrowedView` (for pack verbs) or
//!   `core_memory::read_row` / reader checks (for core Memory verbs) for THIS caller are ever
//!   returned as Replica units or added to `opened`. Held/private rows and rooms the caller cannot
//!   see are NEVER shipped or opened.
//! - Search calls (`memory.search` or any pack verb invoking `plain_search` / `search_each`) are
//!   forwarded to the home/peer when reachable (`partial: false`), and answered locally with
//!   `partial: true` when the link is cut.

use super::{BodyOut, Flight, FromOuter, Judged, Ran, hands, judge_flight, room_seat, run_cut};
use crate::Gate;
use crate::host::{
    PeerReadOutcome, PeerReadRequest, PeerReadResponse, PresentedWire, ServedWire, ShownWire,
    SourcesWire,
};
use crate::judge;
use crate::receive::handed::carriage_of;
use crate::receive::send::admitted_row_units;
use crate::types::{CallId, CallReq, Origin, ReadState, ServedRow, Times};
use crate::verbs::VerbBody;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_machine::MachineId;
use core_pack::VerbEntry;
use core_pack_api::{Access, VerbMark};
use core_replica::Carriage;
use core_rows::conversation::{
    KEPT_TABLES, TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN, conversation_of,
};
use core_rows::memory::{TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD};
use core_rows::scope::Place;
use core_rows::store::{RowKey, View};
use core_scope::ScopeValueRules;
use core_store::Snapshot;
use std::collections::BTreeSet;

/// True when a read verb reads content (a pack's read, or a Memory content read) rather than
/// purely local vault structure (scope/people/grant/setting/machine/replica/vault/etc.).
fn may_read_content(owner: &Name, verb: &Name) -> bool {
    if *owner != core_pack::CORE {
        return true;
    }
    matches!(
        verb.as_str(),
        "memory.read_row"
            | "memory.read_by_kind"
            | "memory.read_by_place"
            | "memory.read_by_time"
            | "memory.read_document"
            | "memory.read_document_at"
            | "memory.search"
    )
}

/// True for a verb that lists rows: one its pack marks so (`VerbMark::ListsRows`), or a list of Memory's own.
fn lists_rows(verb: &VerbEntry) -> bool {
    verb.marks.contains(&VerbMark::ListsRows)
        || matches!(
            verb.decl.name.as_str(),
            "memory.read_by_kind" | "memory.read_by_place" | "memory.read_by_time"
        )
}

fn has_content_row(served: &[ServedRow]) -> bool {
    served
        .iter()
        .any(|s| core_replica::is_content(&s.key.table))
}

/// True when this shallow machine holds a thin index entry (visible to `judged`'s caller) inside
/// `place` belonging to `owner` whose target content row is not yet stored locally.
fn has_unopened_thin_index(
    snapshot: &Snapshot,
    owner: &Name,
    place: &Place,
    judged: &Judged,
) -> bool {
    let scope = judged.context().scope;
    for (_, row) in snapshot.scan(&core_replica::TABLE_THIN_INDEX, b"") {
        let Ok(entry) = row.read_in_form::<core_replica::ThinIndexEntry>() else {
            continue;
        };
        if !row.place.is_inside(place) {
            continue;
        }
        if *owner != core_pack::CORE && !entry.kind.is_under(owner) {
            continue;
        }
        if snapshot.get(&entry.target).is_some() {
            continue;
        }
        if !scope.admits(&row.place, row.stamp.when, 0)
            || !core_memory::readers_field_admits(snapshot, &scope, &row)
        {
            continue;
        }
        if core_memory::presence(snapshot, &entry.target)
            .is_some_and(|p| p != core_memory::PresenceState::Shown)
        {
            continue;
        }
        return true;
    }
    false
}

pub(super) fn needs_peer(read: &ReadState, f: &Flight, judged: &Judged) -> bool {
    read.copy.joined
        && read.folded.rooted
        && f.from_outer.peer_auth.is_some()
        && matches!(f.origin, Origin::Host)
        && matches!(judged.verb.access, Access::Read)
        && judged.verb.logged_in.is_none()
        && Gate::shallow_at(
            read.copy,
            &read.folded,
            read.machine,
            &read.tables,
            &read.snapshot,
            read.times,
        )
        && may_read_content(&f.row.owner, &judged.verb.name)
        && super::callers_admit_at(&judged.verb, &f.row.owner, &f.origin, false, false).is_ok()
        && run_cut::cut_for(read, f).ok().flatten().is_none()
}

fn fetch_from_peer(
    gate: &Gate,
    f: &Flight,
    judged: &Judged,
    want_units: bool,
) -> Result<(MachineId, PeerReadResponse), Refusal> {
    let Some(peer) = gate.fetch_peer() else {
        return Err(Refusal::new(
            core_replica::words::PEER_UNREACHABLE,
            "no peer machine is known to fetch from",
        ));
    };
    let Some(port) = gate.ports.peer_fetch.as_ref() else {
        return Err(Refusal::new(
            core_replica::words::PEER_UNREACHABLE,
            "no peer fetch transport is wired on this host",
        ));
    };
    let Some((challenge, presented)) = f.from_outer.peer_auth.as_ref() else {
        return Err(Refusal::new(
            core_replica::words::PEER_UNREACHABLE,
            "no caller proof is attached for peer read",
        ));
    };
    let req = PeerReadRequest {
        from_machine: MachineId(gate.machine),
        challenge: challenge.clone(),
        presented: PresentedWire::from(presented),
        for_whom: f.for_whom,
        verb: judged.verb.name.clone(),
        input: f.input.clone(),
        place: f.place,
        want_units,
    };
    let resp = port.fetch_read(peer, &req)?;
    Ok((peer, resp))
}

fn remote_body_out(
    output: Vec<u8>,
    sources: core_scope::reader::Sources,
    served: Vec<ServedWire>,
    read_inside: Vec<RowKey>,
    shown: Vec<core_scope::audience::Shown>,
    floor: Option<core_rows::readers::Readers>,
    partial: bool,
) -> BodyOut {
    // Objective 52: a row the peer does not say it handed whole is no use of it here.
    let weighed = served
        .iter()
        .filter(|row| !row.handed)
        .map(|row| row.key.clone())
        .collect();
    BodyOut {
        output,
        exact_grants: None,
        batch: core_rows::store::Batch::new(),
        acts: Vec::new(),
        outside: Vec::new(),
        bound: core_rows::store::Batch::new(),
        gate_ops: Vec::new(),
        shown,
        sources,
        served: served.into_iter().map(Into::into).collect(),
        weighed,
        read_inside,
        asked: Vec::new(),
        after: hands::After::Nothing,
        staged: Default::default(),
        read_bytes: false,
        arms: Vec::new(),
        work: Vec::new(),
        work_about: Vec::new(),
        logged_from: Vec::new(),
        next: Default::default(),
        made: Default::default(),
        ends_in: None,
        named: Default::default(),
        paid: Default::default(),
        floor,
        held_from_helper: false,
        run_facts: Vec::new(),
        searched: false,
        partial,
    }
}

fn finish_remote(
    judged: &Judged,
    times: Times,
    outcome: PeerReadOutcome,
    partial: bool,
) -> Result<BodyOut, Refusal> {
    match outcome {
        PeerReadOutcome::Done {
            output,
            sources,
            served,
            read_inside,
            shown,
            floor,
        } => {
            let sources: core_scope::reader::Sources = sources.into();
            // SC26: verify proved sources and audience on this machine before accepting any output
            // or caching any Replica units.
            judged.audience.bind_sources(&sources, times.authority)?;
            let shown = shown.into_iter().map(Into::into).collect();
            Ok(remote_body_out(
                output,
                sources,
                served,
                read_inside,
                shown,
                floor,
                partial,
            ))
        }
        PeerReadOutcome::Refused { refusal } => Err(refusal),
    }
}

/// Runs the verb's body locally, or — when this machine is a shallow copy — performs on-demand
/// peer fetch (caching authorized Replica units locally and recording opened items in
/// `replica.follows`) or forwards searches to the home/peer (marking offline local searches
/// `partial: true`).
pub(super) fn run_body_or_fetch(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    times: Times,
) -> Result<Ran, Refusal> {
    if !needs_peer(read, f, judged) {
        return room_seat::run_body_guarded(gate, read, f, judged, times);
    }
    run_shallow_body_or_fetch(gate, read, f, judged, times)
}

#[inline(never)]
fn run_shallow_body_or_fetch(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    times: Times,
) -> Result<Ran, Refusal> {
    // Read verb whose pack body is not compiled on this shallow machine: forward to peer that has it.
    if matches!(f.row.body, VerbBody::NotHere) {
        return match fetch_from_peer(gate, f, judged, false) {
            Ok((_, resp)) => finish_remote(judged, times, resp.outcome, false).map(Ran::Answered),
            Err(refusal) if refusal.word != core_replica::words::PEER_UNREACHABLE => Err(refusal),
            Err(_) => room_seat::run_body_guarded(gate, read, f, judged, times),
        };
    }

    let local = room_seat::run_body_guarded(gate, read, f, judged, times);
    let is_search = judged.verb.name == crate::core_body::part_a::memory::SEARCH
        || matches!(&local, Ok(Ran::Answered(out)) if out.searched);

    if is_search {
        return match fetch_from_peer(gate, f, judged, false) {
            Ok((_, resp)) => finish_remote(judged, times, resp.outcome, false).map(Ran::Answered),
            Err(refusal) if refusal.word != core_replica::words::PEER_UNREACHABLE => Err(refusal),
            Err(_) => match local {
                Ok(Ran::Answered(mut out)) => {
                    out.partial = true;
                    Ok(Ran::Answered(out))
                }
                other => other,
            },
        };
    }

    let needs_fetch = match &local {
        Err(refusal) => !refusal.word.as_str().ends_with("input_unreadable"),
        Ok(Ran::Answered(out)) => {
            !has_content_row(&out.served)
                || (lists_rows(&f.row.entry)
                    && has_unopened_thin_index(
                        &read.snapshot,
                        &f.row.owner,
                        &judged.input.place,
                        judged,
                    ))
        }
        Ok(Ran::WaitsOn(..)) => false,
    };

    if !needs_fetch {
        return local;
    }

    let (peer, resp) = match fetch_from_peer(gate, f, judged, true) {
        Ok(got) => got,
        Err(refusal) if refusal.word != core_replica::words::PEER_UNREACHABLE => {
            return Err(refusal);
        }
        Err(_) => return local,
    };

    let body_out = finish_remote(judged, times, resp.outcome, false)?;
    if !resp.units.is_empty() {
        let _ = gate.receive(peer, resp.units, times);
    }
    if !resp.opened.is_empty() {
        let _ = gate.record_opened(&resp.opened, times);
    }
    Ok(Ran::Answered(body_out))
}

/// Extracts the canonical opened root key (conversation or entity or standalone content key)
/// from a served content row key.
fn opened_root_of(snapshot: &Snapshot, key: &RowKey) -> Option<RowKey> {
    if !core_replica::is_content(&key.table) || key.table.is_under(&Name::new("memory.index")) {
        return None;
    }
    if KEPT_TABLES.contains(&key.table) {
        return conversation_of(key);
    }
    if key.table == TABLE_ENTITY || key.table == TABLE_RECORD {
        return Some(key.clone());
    }
    if key.table == core_memory::shapes::TABLE_DOCUMENT || key.table == TABLE_CLAIM {
        let first = key
            .key
            .get(..33)
            .filter(|id| Id::from_stored(id).is_some())?;
        return Some(RowKey::new(TABLE_ENTITY, first.to_vec()));
    }
    if let Some(first) = key.key.get(..33)
        && Id::from_stored(first).is_some()
    {
        let conv = RowKey::new(TABLE_CONVERSATION, first.to_vec());
        if snapshot.get(&conv).is_some() {
            return Some(conv);
        }
        let ent = RowKey::new(TABLE_ENTITY, first.to_vec());
        if snapshot.get(&ent).is_some() {
            return Some(ent);
        }
    }
    Some(key.clone())
}

/// Collects the authorized content rows and opened root keys for a completed pack read on the
/// serving peer. Every row included MUST have been served by `out.served` OR pass
/// `judged.view(&read).get(&k)` (full `NarrowedView` authorization for this caller!).
fn row_admitted_by_carriage(carriage: &Carriage, key: &RowKey, place: &Place) -> bool {
    let is_content_or_mark = core_replica::is_content(&key.table)
        || key.table.is_under(&core_rows::memory::MEMORY)
        || core_rows::conversation::KEPT_TABLES.contains(&key.table)
        || key.table == core_replica::TABLE_DELETE_MARK;
    if *place == core_vault::log::log_place() && !is_content_or_mark {
        return true;
    }
    // Marks (`TABLE_MARK`, `TABLE_DELETE_MARK`) must also pass `carriage.admits(place)`,
    // never `carriage.admits_world(place.world)`.
    carriage.admits(place)
}

fn served_admitted_by_carriage(
    snapshot: &Snapshot,
    carriage: &Carriage,
    served: &[ServedRow],
    read_inside: &[RowKey],
) -> bool {
    served
        .iter()
        .all(|s| row_admitted_by_carriage(carriage, &s.key, &s.place))
        && read_inside.iter().all(|k| {
            snapshot
                .get(k)
                .is_some_and(|r| row_admitted_by_carriage(carriage, k, &r.place))
        })
}

fn keys_admitted_by_carriage(
    snapshot: &Snapshot,
    carriage: &Carriage,
    keys: &BTreeSet<RowKey>,
) -> bool {
    keys.iter().all(|k| {
        snapshot
            .get(k)
            .is_some_and(|r| row_admitted_by_carriage(carriage, k, &r.place))
    })
}

fn collect_pack_units(
    read: &ReadState,
    owner: &Name,
    judged: &Judged,
    out: &BodyOut,
    peer_carriage: &Carriage,
) -> (BTreeSet<RowKey>, BTreeSet<RowKey>) {
    let mut ship = BTreeSet::new();
    let mut opened = BTreeSet::new();
    let mut served_places: BTreeSet<Place> = BTreeSet::new();

    for s in &out.served {
        if core_replica::is_content(&s.key.table)
            && !s.key.table.is_under(&Name::new("memory.index"))
        {
            ship.insert(s.key.clone());
            served_places.insert(s.place);
            if let Some(root) = opened_root_of(&read.snapshot, &s.key) {
                opened.insert(root);
            }
        }
    }
    for k in &out.read_inside {
        if core_replica::is_content(&k.table) && !k.table.is_under(&Name::new("memory.index")) {
            ship.insert(k.clone());
            if let Some(row) = read.snapshot.get(k) {
                served_places.insert(row.place);
            }
            if let Some(root) = opened_root_of(&read.snapshot, k) {
                opened.insert(root);
            }
        }
    }

    // For each opened conversation, include its conversation row, sessions, turns, messages, and
    // travelling pack index/aux rows that THIS caller is authorized to read through `NarrowedView`,
    // so offline reads (in any sort order or single-turn reads) work identically while private
    // threads hidden from this caller are never included.
    let caller_view = judged.view(read);
    let pack_tables: Vec<Name> = read
        .tables
        .kinds
        .iter()
        .filter(|d| &d.owner == owner && d.what.travels() && d.what.table.is_under(owner))
        .map(|d| d.what.table.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let conv_roots: Vec<RowKey> = opened
        .iter()
        .filter(|k| k.table == TABLE_CONVERSATION)
        .cloned()
        .collect();
    for conv_key in conv_roots {
        let Some(conv_row) = caller_view.get(&conv_key) else {
            // Caller cannot read this conversation row; do not expand or open it.
            opened.remove(&conv_key);
            continue;
        };
        ship.insert(conv_key.clone());
        let mut allowed_places = served_places.clone();
        allowed_places.insert(conv_row.place);
        let prefix = &conv_key.key;
        for table in [TABLE_SESSION, TABLE_TURN, TABLE_MESSAGE] {
            for (raw_k, row) in caller_view.scan(&table, prefix) {
                let key = RowKey::new(table.clone(), raw_k);
                if row_admitted_by_carriage(peer_carriage, &key, &row.place) {
                    allowed_places.insert(row.place);
                    ship.insert(key);
                }
            }
        }
        for table in &pack_tables {
            for (raw_k, row) in caller_view.scan(table, prefix) {
                let key = RowKey::new(table.clone(), raw_k);
                if allowed_places.contains(&row.place)
                    && row_admitted_by_carriage(peer_carriage, &key, &row.place)
                {
                    ship.insert(key);
                }
            }
        }
    }

    (ship, opened)
}

/// Collects the authorized content rows and opened root keys for a completed core Memory read on
/// the serving peer. Because `BodyOf::Core` uses an unnarrowed `NarrowedView`, every candidate row
/// is explicitly re-verified through `core_memory::read_row` / `readers_field_admits` / `cx.scope`.
fn collect_core_units(
    read: &ReadState,
    judged: &Judged,
    out: &BodyOut,
) -> (BTreeSet<RowKey>, BTreeSet<RowKey>) {
    let scope = judged.context().scope;
    let mut ship = BTreeSet::new();
    let mut opened = BTreeSet::new();

    for s in &out.served {
        let key = &s.key;
        if !core_replica::is_content(&key.table) || key.table.is_under(&Name::new("memory.index")) {
            continue;
        }
        if key.table == core_memory::shapes::TABLE_DOCUMENT {
            if let Some(first) = key.key.get(..33)
                && Id::from_stored(first).is_some()
            {
                let entity = RowKey::new(TABLE_ENTITY, first.to_vec());
                if core_memory::read_row(&read.snapshot, &scope, &entity).is_some()
                    && let Some(doc_row) = read.snapshot.get(key)
                    && scope.admits(&doc_row.place, doc_row.stamp.when, 0)
                    && core_memory::readers_field_admits(&read.snapshot, &scope, &doc_row)
                {
                    ship.insert(entity.clone());
                    ship.insert(key.clone());
                    opened.insert(entity);
                }
            }
        } else if core_memory::read_row(&read.snapshot, &scope, key).is_some() {
            ship.insert(key.clone());
            if let Some(root) = opened_root_of(&read.snapshot, key) {
                opened.insert(root);
            }
        }
    }

    (ship, opened)
}

impl Gate {
    /// Serves an authenticated on-demand read or forwarded search from peer machine `from_peer`.
    ///
    /// Strictly enforces:
    /// 1. This vault serves and this copy has joined.
    /// 2. `from_peer` matches `req.from_machine` and `req.challenge.machine`, same vault, `from_peer`
    ///    is standing in the vault, and `from_peer`'s `Carriage` admits `req.place`.
    /// 3. `req.verb` is a non-logged, non-`CoreOnly` `Access::Read` verb.
    /// 4. Caller identity is independently proved via `judge::prove_actor` over `req.challenge` and
    ///    judged via `judge_flight` (Grant, power, Sight, Readers, Settings).
    /// 5. Only rows admitted by the caller's `NarrowedView` / Memory read rules AND `from_peer`'s
    ///    `Carriage` are encoded as Replica units or added to `opened`.
    pub fn serve_peer_read(
        &mut self,
        from_peer: MachineId,
        req: PeerReadRequest,
        times: Times,
    ) -> Result<PeerReadResponse, Refusal> {
        self.serves()?;
        if !self.copy.joined {
            return Err(Refusal::new(
                core_replica::copies::words::WAITS_FOR_JOIN,
                "this copy has not joined and serves no peer read",
            ));
        }
        if from_peer != req.from_machine || req.challenge.machine != from_peer.0 {
            return Err(Refusal::new(
                core_people::words::BAD_PROOF,
                "the peer read request's challenge does not match the proved requesting machine",
            ));
        }
        if req.challenge.vault != self.folded.vault.vault() {
            return Err(Refusal::new(
                core_people::words::BAD_PROOF,
                "the peer read request names another vault",
            ));
        }
        let peer_carriage = carriage_of(&self.folded.grant, from_peer, times.authority);
        if !self.folded.machine.is_in(&from_peer) || !peer_carriage.admits(&req.place) {
            return Err(Refusal::new(
                core_replica::words::NOT_CARRIED_HERE,
                "the requesting machine is not standing or its Grant does not admit this place",
            ));
        }

        let read = self.read_state(times);
        let Some(row) = read.verbs.get(&req.verb).cloned() else {
            return Ok(PeerReadResponse {
                outcome: PeerReadOutcome::Refused {
                    refusal: Refusal::new(
                        crate::words::NO_SUCH_VERB,
                        format!("no verb {} is in the table of verbs", req.verb),
                    ),
                },
                units: Vec::new(),
                opened: Vec::new(),
            });
        };
        super::callers_admit_at(&row.entry.decl, &row.owner, &Origin::Host, false, false)?;
        if !matches!(row.entry.decl.access, Access::Read) || row.entry.decl.logged_in.is_some() {
            return Err(Refusal::new(
                crate::words::NOT_AVAILABLE_HERE,
                format!("peer read serves pure read verbs only, not {}", req.verb),
            ));
        }

        let req_hash = core_base::fingerprint::file_hash(&req.input);
        let call = CallId::of(&[
            b"peer_read",
            &from_peer.0.to_stored(),
            &req.challenge.nonce,
            &req.challenge.at.0.to_le_bytes(),
            &times.recording.0.to_le_bytes(),
            req.verb.as_str().as_bytes(),
            &req_hash,
        ]);
        let call_req = CallReq {
            call,
            verb: req.verb.clone(),
            input: req.input.clone(),
            presented: req.presented.into(),
            for_whom: req.for_whom,
            place: req.place,
        };
        let actor = match judge::prove_actor(&read, &call_req, &Origin::Host, &req.challenge) {
            Ok(actor) => actor,
            Err(refusal) => {
                return Ok(PeerReadResponse {
                    outcome: PeerReadOutcome::Refused { refusal },
                    units: Vec::new(),
                    opened: Vec::new(),
                });
            }
        };
        let request = crate::commit::request_digest(&call_req, &actor.holder());
        let is_pack_body = matches!(
            row.body,
            VerbBody::Pack(_)
                | VerbBody::Sandboxed { .. }
                | VerbBody::Wasm { .. }
                | VerbBody::Organ { .. }
        );
        let owner = row.owner.clone();
        let flight = Flight {
            call,
            row,
            origin: Origin::Host,
            actor,
            request,
            input: call_req.input,
            place: call_req.place,
            for_whom: call_req.for_whom,
            resumed: None,
            hold: None,
            clear: Vec::new(),
            waited: None,
            notes: Vec::new(),
            from_outer: FromOuter::default(),
            heard: None,
            hooks_floor: None,
        };
        let judged = match judge_flight(self, &read, &flight, false) {
            Ok(judged) => judged,
            Err(refusal) => {
                return Ok(PeerReadResponse {
                    outcome: PeerReadOutcome::Refused { refusal },
                    units: Vec::new(),
                    opened: Vec::new(),
                });
            }
        };
        if !peer_carriage.admits(&judged.input.place) {
            return Err(Refusal::new(
                core_replica::words::NOT_CARRIED_HERE,
                "the requesting machine's Grant does not admit the act's place",
            ));
        }

        let ran = room_seat::run_body_guarded(self, &read, &flight, &judged, times);
        match ran {
            Err(refusal) => Ok(PeerReadResponse {
                outcome: PeerReadOutcome::Refused { refusal },
                units: Vec::new(),
                opened: Vec::new(),
            }),
            Ok(Ran::WaitsOn(..)) => Err(Refusal::new(
                crate::words::NOT_AVAILABLE_HERE,
                "a peer read cannot park waiting on an inner hold",
            )),
            Ok(Ran::Answered(out)) => {
                if !served_admitted_by_carriage(
                    &read.snapshot,
                    &peer_carriage,
                    &out.served,
                    &out.read_inside,
                ) {
                    return Err(Refusal::new(
                        core_replica::words::NOT_CARRIED_HERE,
                        "a served row or inner read lies outside the requesting machine's Grant",
                    ));
                }
                if let Err(refusal) = judged.audience.bind_sources(&out.sources, times.authority) {
                    return Ok(PeerReadResponse {
                        outcome: PeerReadOutcome::Refused { refusal },
                        units: Vec::new(),
                        opened: Vec::new(),
                    });
                }
                let (units, opened) = if req.want_units {
                    let (ship, opened) = if is_pack_body {
                        collect_pack_units(&read, &owner, &judged, &out, &peer_carriage)
                    } else {
                        collect_core_units(&read, &judged, &out)
                    };
                    if !keys_admitted_by_carriage(&read.snapshot, &peer_carriage, &ship)
                        || !keys_admitted_by_carriage(&read.snapshot, &peer_carriage, &opened)
                    {
                        return Err(Refusal::new(
                            core_replica::words::NOT_CARRIED_HERE,
                            "a row to ship lies outside the requesting machine's Grant",
                        ));
                    }
                    let units = admitted_row_units(self, &read.snapshot, from_peer, times, &ship);
                    (units, opened.into_iter().collect())
                } else {
                    (Vec::new(), Vec::new())
                };
                // Objective 52: the asking machine is told which rows the body here was handed whole.
                let said = |row: ServedRow| ServedWire {
                    handed: !out.weighed.contains(&row.key),
                    ..row.into()
                };
                let outcome = PeerReadOutcome::Done {
                    output: out.output,
                    sources: SourcesWire::from(&out.sources),
                    served: out.served.into_iter().map(said).collect(),
                    read_inside: out.read_inside,
                    shown: out.shown.iter().map(ShownWire::from).collect(),
                    floor: out.floor,
                };
                Ok(PeerReadResponse {
                    outcome,
                    units,
                    opened,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_body::part_a::memory::{
        self as memory_verbs, DocumentAt, DocumentEditForm, DocumentEdited, PutEntityInput,
        SearchHit, SearchQuery,
    };
    use crate::core_body::part_a::scope::{self as scope_verbs, RoomAdd};
    use crate::core_body::part_b::grant::RoleArgs;
    use crate::core_body::part_b::machine::{REDEEM, SHOW_LINK, ShowLinkArgs};
    use crate::core_body::part_b::people::{EnrolKeyArgs, InvitationArgs, InviteArgs, Invited};
    use crate::core_body::part_b::replica::{THIN_INDEX, ThinIndexArgs, ThinIndexSeen};
    use crate::host::{PeerFetchPort, Ports};
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::receive::exchange_until_quiet;
    use crate::types::CallAnswer;
    use core_base::fingerprint::Purpose;
    use core_decls::grant::{Holder, roles};
    use core_grant::Reach;
    use core_machine::MachineClass;
    use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
    use core_memory::entity_key;
    use core_pack_api::{ActInput, Declaration, Version};
    use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
    use core_people::{PersonId, PersonKind, Presented};
    use core_rows::document::DocumentId;
    use core_rows::memory::{EntityId, Source};
    use core_rows::scope::{Moment, Place};
    use core_rows::store::{DocumentForm, Indexed, KindDecl, ReaderRule, Shape};
    use core_secret::{KeyHandle, Keystore};
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    fn world() -> Place {
        Place::whole_world(Id::of(Purpose::new("test.gate.shallow_read"), &[b"world"]))
    }

    fn frame<T: serde::Serialize>(args: &T, place: Option<Place>) -> Vec<u8> {
        ActInput {
            place,
            args: postcard::to_allocvec(args).expect("args encode"),
            ..Default::default()
        }
        .encode()
    }

    fn call_with_key<T: serde::Serialize>(
        gate: &mut Gate,
        ks: &Keystore,
        key: &KeyHandle,
        name: &str,
        verb: Name,
        args: &T,
        place: Place,
        frame_place: Option<Place>,
        t: Times,
    ) -> CallAnswer {
        let call = CallId::of(&[name.as_bytes()]);
        let pubkey = ks.public(key).expect("pubkey");
        let msg = gate.challenge_for(call, t).message();
        let sig = ks
            .sign(key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
            .expect("sign");
        gate.call(
            CallReq {
                call,
                verb,
                input: frame(args, frame_place),
                presented: Presented::Key {
                    key: pubkey,
                    signature: sig,
                },
                for_whom: None,
                place,
            },
            t,
        )
    }

    fn owner_call<T: serde::Serialize>(
        gate: &mut Gate,
        name: &str,
        verb: Name,
        args: &T,
        place: Place,
        frame_place: Option<Place>,
        t: Times,
    ) -> CallAnswer {
        let call = CallId::of(&[name.as_bytes()]);
        let presented = gate.present_signing_key(call, t).expect("owner key");
        gate.call(
            CallReq {
                call,
                verb,
                input: frame(args, frame_place),
                presented,
                for_whom: None,
                place,
            },
            t,
        )
    }

    fn done_out<O: serde::de::DeserializeOwned>(
        ans: CallAnswer,
        what: &str,
    ) -> (O, crate::Receipt) {
        match ans {
            CallAnswer::Done { output, receipt } => (
                postcard::from_bytes(&output)
                    .unwrap_or_else(|e| panic!("{what} decode failed: {e}")),
                receipt,
            ),
            other => panic!("{what} expected Done, got {other:?}"),
        }
    }

    fn test_kinds_pack() -> Declaration {
        let mut d = Declaration::new(Name::new("shallowtest"), Version::new(0, 1, 0));
        let mut open = KindDecl::new(
            Name::new("shallowtest.item"),
            TABLE_ENTITY,
            Shape::Entity {
                document: Some(DocumentForm::Text),
            },
        );
        open.indexed = Indexed {
            words: true,
            vector: false,
            graph: false,
        };
        let private = KindDecl::new(
            Name::new("shallowtest.secret"),
            TABLE_ENTITY,
            Shape::Entity {
                document: Some(DocumentForm::Text),
            },
        )
        .read_by(ReaderRule::Holders);
        d.kinds = vec![open, private];
        d
    }

    struct InMemoryPeerFetch {
        home: Arc<Mutex<Gate>>,
        online: Arc<AtomicBool>,
        fetches: Arc<AtomicUsize>,
        clock_ms: Arc<std::sync::atomic::AtomicU64>,
    }

    impl PeerFetchPort for InMemoryPeerFetch {
        fn fetch_read(
            &self,
            _to: MachineId,
            request: &PeerReadRequest,
        ) -> Result<PeerReadResponse, Refusal> {
            if !self.online.load(Ordering::SeqCst) {
                return Err(Refusal::new(
                    core_replica::words::PEER_UNREACHABLE,
                    "link is cut",
                ));
            }
            self.fetches.fetch_add(1, Ordering::SeqCst);
            let mut home = self.home.lock().unwrap();
            let now = at(self.clock_ms.load(Ordering::SeqCst));
            home.serve_peer_read(request.from_machine, request.clone(), now)
        }
    }

    fn enrol_member(
        home: &mut Gate,
        ks: &mut Keystore,
        label: &str,
        w: Place,
        t_base: u64,
    ) -> (PersonId, KeyHandle) {
        let inv: Invited = done_out(
            owner_call(
                home,
                &format!("invite-{label}"),
                crate::core_body::part_b::people::INVITE,
                &InviteArgs {
                    kind: PersonKind::Human,
                    label: label.into(),
                    lasts: 86_400_000,
                    by_link: false,
                    asks_account: false,
                },
                core_vault::log::log_place(),
                None,
                at(t_base),
            ),
            "invite",
        )
        .0;
        let _ = done_out::<()>(
            owner_call(
                home,
                &format!("accept-{label}"),
                crate::core_body::part_b::people::ACCEPT,
                &InvitationArgs {
                    invitation: inv.invitation,
                },
                core_vault::log::log_place(),
                None,
                at(t_base + 1),
            ),
            "accept",
        );
        let _ = done_out::<()>(
            owner_call(
                home,
                &format!("role-{label}"),
                crate::core_body::part_b::grant::GIVE_ROLE,
                &RoleArgs {
                    holder: Holder::person(inv.person),
                    role: roles::MEMBER,
                    reach: Reach::At(w),
                },
                core_vault::log::log_place(),
                None,
                at(t_base + 2),
            ),
            "give_role",
        );
        let handle = ks.generate();
        let pubkey = ks.public(&handle).unwrap();
        let vault = home.folded.vault.vault().unwrap();
        let proof = ks
            .sign(
                &handle,
                PURPOSE_KEY_POSSESSION,
                &possession_message(Some(vault), inv.person, pubkey, KeyClass::Device),
            )
            .unwrap();
        let ans = owner_call(
            home,
            &format!("enrol-{label}"),
            crate::core_body::part_b::people::ENROL_KEY,
            &EnrolKeyArgs {
                person: inv.person,
                key: pubkey,
                class: KeyClass::Device,
                possession: Some(proof),
            },
            core_vault::log::log_place(),
            None,
            at(t_base + 3),
        );
        if let CallAnswer::Held { held, .. } = ans {
            let asks: Vec<crate::core_body::part_b::checkin::OpenAskSeen> = done_out(
                owner_call(
                    home,
                    &format!("asks-{label}"),
                    crate::core_body::part_b::checkin::OPEN_ASKS,
                    &(),
                    core_vault::log::log_place(),
                    None,
                    at(t_base + 4),
                ),
                "open_asks",
            )
            .0;
            let ask = asks
                .into_iter()
                .find(|a| {
                    a.ask == core_checkin::AskId::of(&[&held.0.to_stored(), &a.effect.to_stored()])
                })
                .expect("enrol ask");
            let _ = done_out::<()>(
                owner_call(
                    home,
                    &format!("confirm-{label}"),
                    crate::core_body::part_b::checkin::ANSWER,
                    &crate::core_body::part_b::checkin::AnswerArgs {
                        ask: ask.ask,
                        reply: core_checkin::Reply::ApproveOnce,
                        proof: core_checkin::ProofKind::ConfirmByHand,
                        effect: ask.effect,
                    },
                    core_vault::log::log_place(),
                    None,
                    at(t_base + 5),
                ),
                "confirm enrol",
            );
            home.tick(at(t_base + 6), crate::tick::TickBudget::default());
        }
        (inv.person, handle)
    }

    #[test]
    fn shallow_gate_thin_index_on_demand_fetch_auth_follow_and_partial_search() {
        let pack = test_kinds_pack();
        let w = world();
        let mut home = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![pack.clone()],
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(1_000),
        })
        .expect("home opens");

        // Install the test kinds pack on home.
        let install_call = CallId::of(&[b"install-test-pack"]);
        let install_presented = home.present_signing_key(install_call, at(1_010)).unwrap();
        let install_ans = home.call(
            CallReq {
                call: install_call,
                verb: core_pack::verbs::INSTALL,
                input: ActInput {
                    args: pack.encode(),
                    ..ActInput::default()
                }
                .encode(),
                presented: install_presented,
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            at(1_010),
        );
        assert!(
            matches!(
                install_ans,
                CallAnswer::Done { .. } | CallAnswer::Held { .. }
            ),
            "pack.install must succeed or hold: {install_ans:?}"
        );
        if let CallAnswer::Held { held, .. } = install_ans {
            let asks: Vec<crate::core_body::part_b::checkin::OpenAskSeen> = done_out(
                owner_call(
                    &mut home,
                    "asks-install",
                    crate::core_body::part_b::checkin::OPEN_ASKS,
                    &(),
                    core_vault::log::log_place(),
                    None,
                    at(1_011),
                ),
                "asks",
            )
            .0;
            let ask = asks
                .into_iter()
                .find(|a| {
                    a.ask == core_checkin::AskId::of(&[&held.0.to_stored(), &a.effect.to_stored()])
                })
                .expect("install ask");
            let _ = done_out::<()>(
                owner_call(
                    &mut home,
                    "confirm-install",
                    crate::core_body::part_b::checkin::ANSWER,
                    &crate::core_body::part_b::checkin::AnswerArgs {
                        ask: ask.ask,
                        reply: core_checkin::Reply::ApproveOnce,
                        proof: core_checkin::ProofKind::ConfirmByHand,
                        effect: ask.effect,
                    },
                    core_vault::log::log_place(),
                    None,
                    at(1_012),
                ),
                "confirm install",
            );
            home.tick(at(1_013), crate::tick::TickBudget::default());
        }
        home.tick(at(1_015), crate::tick::TickBudget::default());

        let mut ks = Keystore::in_memory();
        let (alice, alice_key) = enrol_member(&mut home, &mut ks, "Alice", w, 1_100);
        let (_bob, bob_key) = enrol_member(&mut home, &mut ks, "Bob", w, 1_200);

        // Create a room with Alice (not Bob).
        let room_place = Place {
            relationship: core_rows::scope::Axis::One(Id::of(
                Purpose::new("test.gate.shallow_read"),
                &[b"room-1"],
            )),
            ..w
        };
        let room_id: Id = done_out(
            owner_call(
                &mut home,
                "make-room",
                scope_verbs::MAKE_ROOM,
                &(),
                room_place,
                Some(room_place),
                at(1_300),
            ),
            "make_room",
        )
        .0;
        let _ = done_out::<core_scope::Roster>(
            owner_call(
                &mut home,
                "add-alice-room",
                scope_verbs::ADD_TO_ROOM,
                &RoomAdd {
                    room: room_id,
                    who: alice.0,
                    history: scope_verbs::History::Full,
                    role: None,
                },
                room_place,
                Some(room_place),
                at(1_305),
            ),
            "add alice to room",
        );

        // Create two open items (item1 and item2) + one private/held item by Alice.
        let put_item = |gate: &mut Gate,
                        ks: &Keystore,
                        key: &KeyHandle,
                        tag: &str,
                        kind: &'static str,
                        label: &str,
                        doc_text: &str,
                        ms: u64|
         -> EntityId {
            let (key_row, _): (RowKey, _) = done_out(
                call_with_key(
                    gate,
                    ks,
                    key,
                    &format!("put-{tag}"),
                    memory_verbs::PUT_ENTITY,
                    &PutEntityInput {
                        kind: Name::new(kind),
                        label: label.into(),
                        fields: BTreeMap::new(),
                        level: 0,
                        origin: tag.as_bytes().to_vec(),
                        written_from: Vec::new(),
                    },
                    w,
                    Some(w),
                    at(ms),
                ),
                "put_entity",
            );
            let eid = EntityId(Id::from_stored(&key_row.key).expect("entity id"));
            let _ = done_out::<DocumentEdited>(
                call_with_key(
                    gate,
                    ks,
                    key,
                    &format!("edit-{tag}"),
                    memory_verbs::EDIT_DOCUMENT,
                    &DocumentEditForm::splice(
                        eid,
                        0,
                        0,
                        doc_text.into(),
                        Source::UserStated,
                        Vec::new(),
                    ),
                    w,
                    Some(w),
                    at(ms + 1),
                ),
                "edit_document",
            );
            eid
        };

        let item1 = put_item(
            &mut home,
            &ks,
            &alice_key,
            "item1",
            "shallowtest.item",
            "Alpha Guide",
            "sapphire local body",
            1_400,
        );
        let item2 = put_item(
            &mut home,
            &ks,
            &alice_key,
            "item2",
            "shallowtest.item",
            "Beta Almanac",
            "quicksilver remote only",
            1_410,
        );
        let secret = put_item(
            &mut home,
            &ks,
            &alice_key,
            "secret",
            "shallowtest.secret",
            "Alice Private Entry",
            "obsidian secret words",
            1_420,
        );

        // Pair shallow machine B at DEFAULT residence (Shallow — do NOT set FullCopy!).
        let online = Arc::new(AtomicBool::new(true));
        let fetches = Arc::new(AtomicUsize::new(0));
        let clock_ms = Arc::new(std::sync::atomic::AtomicU64::new(1_500));
        let home = Arc::new(Mutex::new(home));
        let fetch_port = Arc::new(InMemoryPeerFetch {
            home: home.clone(),
            online: online.clone(),
            fetches: fetches.clone(),
            clock_ms: clock_ms.clone(),
        });
        let mut shallow = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![pack],
            bodies: Vec::new(),
            ports: Ports {
                peer_fetch: Some(fetch_port),
                ..Ports::default()
            },
            start: Start::Joining,
            first_person: String::new(),
            times: at(1_500),
        })
        .expect("shallow opens joining");

        {
            let mut h = home.lock().unwrap();
            let owner_person = h.first_person().unwrap();
            let offer: ChallengeBoundPin = done_out(
                owner_call(
                    &mut h,
                    "show-link",
                    SHOW_LINK,
                    &ShowLinkArgs {
                        reach: Reach::Vault,
                        answer: Some(LinkAnswer {
                            owner: owner_person,
                            class: MachineClass::Yours,
                        }),
                        temporary: None,
                    },
                    core_vault::log::log_place(),
                    None,
                    at(1_510),
                ),
                "show_link",
            )
            .0;
            let answer = shallow.answer_pairing(&offer, at(1_511)).unwrap();
            let _: MachineId = done_out(
                owner_call(
                    &mut h,
                    "redeem",
                    REDEEM,
                    &answer,
                    core_vault::log::log_place(),
                    None,
                    at(1_512),
                ),
                "redeem",
            )
            .0;
            exchange_until_quiet(&mut h, &mut shallow, at(1_520), 16);
        }

        assert!(
            shallow.is_shallow_copy(at(1_530)),
            "B stays at default Shallow residence"
        );
        assert!(
            shallow.store.snapshot().get(&entity_key(item1)).is_none()
                && shallow.store.snapshot().get(&entity_key(item2)).is_none(),
            "shallow copy holds no unopened entity bodies"
        );

        // 1. Cut link: thin index lists rooms + items for Alice, hides private item & room from Bob!
        online.store(false, Ordering::SeqCst);
        let (alice_idx, _): (ThinIndexSeen, _) = done_out(
            call_with_key(
                &mut shallow,
                &ks,
                &alice_key,
                "thin-alice",
                THIN_INDEX,
                &ThinIndexArgs::default(),
                w,
                None,
                at(1_600),
            ),
            "thin_index alice",
        );
        let alice_titles: Vec<&str> = alice_idx.items.iter().map(|i| i.title.as_str()).collect();
        assert!(alice_titles.contains(&"Alpha Guide"));
        assert!(alice_titles.contains(&"Beta Almanac"));
        assert!(alice_titles.contains(&"Alice Private Entry"));
        assert!(
            alice_idx
                .items
                .iter()
                .any(|i| i.kind == core_scope::TABLE_ROOM)
        );

        let (bob_idx, _): (ThinIndexSeen, _) = done_out(
            call_with_key(
                &mut shallow,
                &ks,
                &bob_key,
                "thin-bob",
                THIN_INDEX,
                &ThinIndexArgs::default(),
                w,
                None,
                at(1_601),
            ),
            "thin_index bob",
        );
        let bob_titles: Vec<&str> = bob_idx.items.iter().map(|i| i.title.as_str()).collect();
        assert!(bob_titles.contains(&"Alpha Guide"));
        assert!(bob_titles.contains(&"Beta Almanac"));
        assert!(
            !bob_titles.contains(&"Alice Private Entry"),
            "Bob must NOT see Alice's held private item in thin index"
        );
        assert!(
            bob_idx
                .items
                .iter()
                .all(|i| i.kind != core_scope::TABLE_ROOM),
            "Bob is not in room 1 and must NOT see it"
        );

        // 2. Reconnect: Alice fetches item1 on demand; Bob is blocked from fetching Alice's secret!
        online.store(true, Ordering::SeqCst);
        clock_ms.store(1_700, Ordering::SeqCst);
        let (doc1, _): (Option<memory_verbs::DocumentSeen>, _) = done_out(
            call_with_key(
                &mut shallow,
                &ks,
                &alice_key,
                "read-doc1-online",
                memory_verbs::READ_DOCUMENT_AT,
                &DocumentAt {
                    document: DocumentId::head(item1),
                    at: None,
                },
                w,
                None,
                at(1_700),
            ),
            "read_document_at online",
        );
        assert_eq!(doc1.expect("item1 doc").text, "sapphire local body");
        assert!(fetches.load(Ordering::SeqCst) >= 1);

        // Bob tries to read Alice's secret through remote fetch -> MUST be refused and cache nothing!
        let bob_secret_ans = call_with_key(
            &mut shallow,
            &ks,
            &bob_key,
            "bob-read-secret",
            memory_verbs::READ_DOCUMENT_AT,
            &DocumentAt {
                document: DocumentId::head(secret),
                at: None,
            },
            w,
            None,
            at(1_705),
        );
        assert!(
            matches!(bob_secret_ans, CallAnswer::Refused { ref refusal, .. } if refusal.word == core_memory::words::NOT_SHOWN),
            "Bob must NOT read Alice's held document via remote fetch: {bob_secret_ans:?}"
        );
        assert!(
            shallow.store.snapshot().get(&entity_key(secret)).is_none(),
            "unauthorized fetch must NOT cache secret on shallow machine"
        );

        // 3. Cut link: item1 still answers offline from shallow's local store!
        online.store(false, Ordering::SeqCst);
        let (doc1_offline, _): (Option<memory_verbs::DocumentSeen>, _) = done_out(
            call_with_key(
                &mut shallow,
                &ks,
                &alice_key,
                "read-doc1-offline",
                memory_verbs::READ_DOCUMENT_AT,
                &DocumentAt {
                    document: DocumentId::head(item1),
                    at: None,
                },
                w,
                None,
                at(1_800),
            ),
            "read_document_at offline",
        );
        assert_eq!(
            doc1_offline.expect("item1 doc offline").text,
            "sapphire local body"
        );

        // 4. Reconnect: edit item1 on home -> sync delivers updated edit automatically via `Follows::opened`!
        online.store(true, Ordering::SeqCst);
        {
            let mut h = home.lock().unwrap();
            let _ = done_out::<DocumentEdited>(
                call_with_key(
                    &mut h,
                    &ks,
                    &alice_key,
                    "edit-item1-followup",
                    memory_verbs::EDIT_DOCUMENT,
                    &DocumentEditForm::splice(
                        item1,
                        0,
                        0,
                        "FOLLOWUP ".into(),
                        Source::UserStated,
                        Vec::new(),
                    ),
                    w,
                    Some(w),
                    at(1_900),
                ),
                "followup edit",
            );
            exchange_until_quiet(&mut h, &mut shallow, at(1_910), 16);
        }
        // Cut link BEFORE reading to prove the update arrived by sync and NOT by re-fetch!
        online.store(false, Ordering::SeqCst);
        let (doc1_synced, _): (Option<memory_verbs::DocumentSeen>, _) = done_out(
            call_with_key(
                &mut shallow,
                &ks,
                &alice_key,
                "read-doc1-synced",
                memory_verbs::READ_DOCUMENT_AT,
                &DocumentAt {
                    document: DocumentId::head(item1),
                    at: None,
                },
                w,
                None,
                at(1_920),
            ),
            "read_document_at synced",
        );
        assert!(
            doc1_synced.expect("synced doc").text.contains("FOLLOWUP"),
            "opened item automatically follows updates via sync"
        );
        assert!(
            shallow.store.snapshot().get(&entity_key(item2)).is_none(),
            "unopened item2 stays index-only"
        );

        // 5. Search online -> forwards to home, finds item2 (`partial == false`);
        //    Search offline -> answers locally with `partial == true`!
        online.store(true, Ordering::SeqCst);
        clock_ms.store(2_000, Ordering::SeqCst);
        let (online_hits, online_receipt): (Vec<SearchHit>, _) = done_out(
            call_with_key(
                &mut shallow,
                &ks,
                &alice_key,
                "search-online",
                memory_verbs::SEARCH,
                &SearchQuery {
                    words: Some("quicksilver".into()),
                    vector: None,
                    tables: vec![TABLE_ENTITY],
                    limit: 10,
                    inside: Vec::new(),
                },
                w,
                None,
                at(2_000),
            ),
            "search online",
        );
        assert!(
            online_hits.iter().any(|h| h.key == entity_key(item2)),
            "online search finds remote-only item2: {online_hits:?}"
        );
        assert!(
            !online_receipt.partial,
            "online forwarded search is complete, not partial"
        );

        online.store(false, Ordering::SeqCst);
        let (offline_hits, offline_receipt): (Vec<SearchHit>, _) = done_out(
            call_with_key(
                &mut shallow,
                &ks,
                &alice_key,
                "search-offline",
                memory_verbs::SEARCH,
                &SearchQuery {
                    words: Some("quicksilver".into()),
                    vector: None,
                    tables: vec![TABLE_ENTITY],
                    limit: 10,
                    inside: Vec::new(),
                },
                w,
                None,
                at(2_010),
            ),
            "search offline",
        );
        assert!(offline_hits.is_empty(), "remote-only item2 is not local");
        assert!(
            offline_receipt.partial,
            "offline search on shallow copy MUST be marked partial"
        );
    }

    #[test]
    fn shallow_read_carriage_blocks_log_place_content_and_cross_place_marks() {
        let w = world().world;
        let project_a = Place {
            project: core_rows::scope::Axis::One(Id::of(
                Purpose::new("test.gate.shallow_read"),
                &[b"project-a"],
            )),
            ..Place::whole_world(w)
        };
        let project_a_rel = Place {
            relationship: core_rows::scope::Axis::One(Id::of(
                Purpose::new("test.gate.shallow_read"),
                &[b"rel-in-a"],
            )),
            ..project_a
        };
        let project_b = Place {
            project: core_rows::scope::Axis::One(Id::of(
                Purpose::new("test.gate.shallow_read"),
                &[b"project-b"],
            )),
            ..Place::whole_world(w)
        };
        let carriage = core_replica::Carriage::at(&[project_a]);
        let log = core_vault::log::log_place();

        // Content, pack-owned content, memory side rows, and delete marks at `log_place()` must
        // NEVER bypass carriage checks.
        for table in [
            core_memory::shapes::TABLE_RECORD,
            core_rows::memory::TABLE_ENTITY,
            core_rows::conversation::TABLE_TURN,
            core_memory::shapes::TABLE_MARK,
            Name::new("memory.lineage"),
            Name::new("notes.note"),
            Name::new("talk.room"),
            Name::new("artifacts.file"),
            core_replica::TABLE_DELETE_MARK,
        ] {
            let key = RowKey::new(table.clone(), b"row".to_vec());
            assert!(
                !row_admitted_by_carriage(&carriage, &key, &log),
                "content/memory/mark table {table} at log_place() must be rejected by project carriage"
            );
        }

        // Non-content authority-log rows at `log_place()` remain admitted.
        for table in [
            Name::new("grant.grant"),
            core_vault::log::TABLE_ACT,
            Name::new("people.person"),
            Name::new("setting.value"),
            Name::new("machine.machine"),
        ] {
            let key = RowKey::new(table.clone(), b"g".to_vec());
            assert!(
                row_admitted_by_carriage(&carriage, &key, &log),
                "non-content authority table {table} at log_place() must remain admitted"
            );
        }

        // Marks at sibling project B or world-wide in the same world must be blocked.
        for table in [
            core_memory::shapes::TABLE_MARK,
            core_replica::TABLE_DELETE_MARK,
        ] {
            let key = RowKey::new(table.clone(), b"m".to_vec());
            assert!(
                !row_admitted_by_carriage(&carriage, &key, &project_b),
                "mark table {table} at sibling project_b must be blocked"
            );
            assert!(
                !row_admitted_by_carriage(&carriage, &key, &Place::whole_world(w)),
                "mark table {table} at parent whole world must be blocked"
            );
            assert!(
                row_admitted_by_carriage(&carriage, &key, &project_a),
                "mark table {table} at admitted project_a must be allowed"
            );
            assert!(
                row_admitted_by_carriage(&carriage, &key, &project_a_rel),
                "mark table {table} inside project_a must be allowed"
            );
        }

        // Content rows at admitted project_a pass; sibling project_b fails.
        let rec = RowKey::new(core_memory::shapes::TABLE_RECORD, b"r".to_vec());
        assert!(row_admitted_by_carriage(&carriage, &rec, &project_a));
        assert!(!row_admitted_by_carriage(&carriage, &rec, &project_b));
    }
}
