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

use super::{BodyOut, Flight, FromOuter, Judged, Ran, judge_flight, room_seat, run_cut};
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
        shown,
        served: served.into_iter().map(Into::into).collect(),
        weighed,
        read_inside,
        floor,
        partial,
        ..BodyOut::new(output, sources)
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
    use crate::call::tests::{
        at, done, refused,
        rooted::{Caller, Device, Vault, enrol_args, open_args},
    };
    use crate::core_body::part_a::memory::{
        self as memory_verbs, DocumentAt, DocumentEditForm, DocumentEdited, PutEntityInput,
        SearchHit, SearchQuery,
    };
    use crate::core_body::part_a::scope::{self as scope_verbs, RoomAdd};
    use crate::core_body::part_b::checkin::{ANSWER, AnswerArgs, OPEN_ASKS, OpenAskSeen};
    use crate::core_body::part_b::grant::{GIVE_ROLE, RoleArgs};
    use crate::core_body::part_b::machine::{REDEEM, SHOW_LINK, ShowLinkArgs};
    use crate::core_body::part_b::people::ENROL_KEY;
    use crate::core_body::part_b::replica::{THIN_INDEX, ThinIndexArgs, ThinIndexSeen};
    use crate::host::{PeerFetchPort, Ports};
    use crate::open::{OpenArgs, Start, vault_place};
    use crate::receive::exchange_until_quiet;
    use crate::types::CallAnswer;
    use core_base::fingerprint::Purpose;
    use core_decls::grant::{Holder, roles};
    use core_grant::Reach;
    use core_machine::MachineClass;
    use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
    use core_memory::entity_key;
    use core_pack_api::{ActInput, Declaration, Version};
    use core_people::PersonKind;
    use core_rows::document::DocumentId;
    use core_rows::memory::{EntityId, Source};
    use core_rows::scope::{Axis, Place};
    use core_rows::store::{DocumentForm, Indexed, KindDecl, ReaderRule, Shape};
    use core_secret::Keystore;
    use proofs_host::openings::{at as frame_at, plain};
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    fn id(name: &[u8]) -> Id {
        Id::of(Purpose::new("test.gate.shallow_read"), &[name])
    }

    fn world() -> Place {
        Place::whole_world(id(b"world"))
    }

    fn decode<T: serde::de::DeserializeOwned>(answer: CallAnswer) -> T {
        postcard::from_bytes(&done(answer).0).expect("decoded gate response")
    }

    fn call(gate: &mut Gate, dev: &Device, verb: Name, input: ActInput, ms: u64) -> CallAnswer {
        let caller = Caller::Device(&dev.keys, &dev.key);
        let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
        let mut req = caller.request(gate, call, verb, input.encode(), at(ms));
        req.place = world();
        gate.call(req, at(ms))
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
        home: Mutex<Vault>,
        online: AtomicBool,
        fetches: AtomicUsize,
        clock_ms: AtomicU64,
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
            home.gate
                .serve_peer_read(request.from_machine, request.clone(), now)
        }
    }

    fn confirm(home: &mut Vault, answer: CallAnswer) {
        let CallAnswer::Held { held, .. } = answer else {
            done(answer);
            return;
        };
        let asks: Vec<OpenAskSeen> = decode(home.call(OPEN_ASKS, &()));
        let ask = asks
            .into_iter()
            .find(|a| {
                a.ask == core_checkin::AskId::of(&[&held.0.to_stored(), &a.effect.to_stored()])
            })
            .expect("held ask");
        let yes = AnswerArgs {
            ask: ask.ask,
            reply: core_checkin::Reply::ApproveOnce,
            proof: core_checkin::ProofKind::ConfirmByHand,
            effect: ask.effect,
        };
        decode::<()>(home.call(ANSWER, &yes));
        home.tick();
    }

    fn enrol_member(home: &mut Vault, label: &str) -> Device {
        let person = home.admit(PersonKind::Human, label);
        let role = RoleArgs {
            holder: Holder::person(person),
            role: roles::MEMBER,
            reach: Reach::At(world()),
        };
        decode::<()>(home.call(GIVE_ROLE, &role));
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        let vault = home.gate.folded.vault.vault().expect("rooted vault");
        let answer = home.call(ENROL_KEY, &enrol_args(Some(vault), person, &keys, &key));
        confirm(home, answer);
        Device { person, keys, key }
    }

    fn prepend(home: &mut Gate, who: &Device, item: EntityId, text: &str, ms: u64) {
        let edit =
            DocumentEditForm::splice(item, 0, 0, text.into(), Source::UserStated, Vec::new());
        decode::<DocumentEdited>(call(
            home,
            who,
            memory_verbs::EDIT_DOCUMENT,
            frame_at(world(), &edit),
            ms,
        ));
    }

    fn put_item(
        home: &mut Gate,
        who: &Device,
        kind: Name,
        label: &str,
        text: &str,
        tag: &str,
        ms: u64,
    ) -> EntityId {
        let put = PutEntityInput {
            kind,
            label: label.into(),
            fields: BTreeMap::new(),
            level: 0,
            origin: tag.as_bytes().to_vec(),
            written_from: Vec::new(),
        };
        let key: RowKey = decode(call(
            home,
            who,
            memory_verbs::PUT_ENTITY,
            frame_at(world(), &put),
            ms,
        ));
        let item = EntityId(Id::from_stored(&key.key).expect("entity id"));
        prepend(home, who, item, text, ms + 1);
        item
    }

    fn pair(home: Vault, pack: Declaration) -> (Gate, Arc<InMemoryPeerFetch>) {
        let peer = Arc::new(InMemoryPeerFetch {
            home: Mutex::new(home),
            online: AtomicBool::new(true),
            fetches: AtomicUsize::new(0),
            clock_ms: AtomicU64::new(1_500),
        });
        let mut shallow = Gate::open(OpenArgs {
            ports: Ports {
                peer_fetch: Some(peer.clone()),
                ..Ports::default()
            },
            start: Start::Joining,
            first_person: String::new(),
            times: at(1_500),
            ..open_args(vec![pack], vec![])
        })
        .expect("shallow joining");
        {
            let mut home = peer.home.lock().unwrap();
            let link = ShowLinkArgs {
                reach: Reach::Vault,
                answer: Some(LinkAnswer {
                    owner: home.owner,
                    class: MachineClass::Yours,
                }),
                temporary: None,
            };
            home.seq = 1_500;
            let offer: ChallengeBoundPin = decode(home.call(SHOW_LINK, &link));
            let answer = shallow.answer_pairing(&offer, at(1_511)).unwrap();
            let _: MachineId = decode(home.call(REDEEM, &answer));
            exchange_until_quiet(&mut home.gate, &mut shallow, at(1_520), 16);
        }
        assert!(shallow.is_shallow_copy(at(1_530)));
        (shallow, peer)
    }

    #[test]
    fn shallow_gate_thin_index_on_demand_fetch_auth_follow_and_partial_search() {
        let pack = test_kinds_pack();
        let mut home = Vault::open(open_args(vec![pack.clone()], vec![]));
        let install = ActInput {
            args: pack.encode(),
            ..ActInput::default()
        };
        let answer = home.call_at(core_pack::verbs::INSTALL, install, vault_place());
        confirm(&mut home, answer);
        home.tick();
        let alice = enrol_member(&mut home, "Alice");
        let bob = enrol_member(&mut home, "Bob");
        let room = Place {
            relationship: Axis::One(id(b"room-1")),
            ..world()
        };
        let room_id: Id = decode(home.call_at(scope_verbs::MAKE_ROOM, frame_at(room, &()), room));
        let add = RoomAdd {
            room: room_id,
            who: alice.person.0,
            history: scope_verbs::History::Full,
            role: None,
        };
        let _: core_scope::Roster =
            decode(home.call_at(scope_verbs::ADD_TO_ROOM, frame_at(room, &add), room));

        let item = Name::new("shallowtest.item");
        let item1 = put_item(
            &mut home.gate,
            &alice,
            item.clone(),
            "Alpha Guide",
            "sapphire local body",
            "item1",
            1_400,
        );
        let item2 = put_item(
            &mut home.gate,
            &alice,
            item,
            "Beta Almanac",
            "quicksilver remote only",
            "item2",
            1_410,
        );
        let secret = put_item(
            &mut home.gate,
            &alice,
            Name::new("shallowtest.secret"),
            "Alice Private Entry",
            "obsidian secret words",
            "secret",
            1_420,
        );
        let (mut shallow, peer) = pair(home, pack);
        let cached = |gate: &Gate, item| gate.store.snapshot().get(&entity_key(item)).is_some();
        assert!(!cached(&shallow, item1) && !cached(&shallow, item2));

        peer.online.store(false, Ordering::SeqCst);
        for (who, private, ms) in [(&alice, true, 1_600), (&bob, false, 1_601)] {
            let index: ThinIndexSeen = decode(call(
                &mut shallow,
                who,
                THIN_INDEX,
                plain(&ThinIndexArgs::default()),
                ms,
            ));
            let titles: Vec<_> = index.items.iter().map(|i| i.title.as_str()).collect();
            assert!(titles.contains(&"Alpha Guide") && titles.contains(&"Beta Almanac"));
            assert_eq!(titles.contains(&"Alice Private Entry"), private);
            assert_eq!(
                index.items.iter().any(|i| i.kind == core_scope::TABLE_ROOM),
                private
            );
        }

        let document = |gate: &mut Gate, who: &Device, item, ms| {
            let args = DocumentAt {
                document: DocumentId::head(item),
                at: None,
            };
            call(gate, who, memory_verbs::READ_DOCUMENT_AT, plain(&args), ms)
        };
        let text = |gate: &mut Gate, ms| {
            decode::<Option<memory_verbs::DocumentSeen>>(document(gate, &alice, item1, ms))
                .expect("opened item")
                .text
        };
        peer.online.store(true, Ordering::SeqCst);
        peer.clock_ms.store(1_700, Ordering::SeqCst);
        assert_eq!(text(&mut shallow, 1_700), "sapphire local body");
        assert!(peer.fetches.load(Ordering::SeqCst) >= 1);
        let denied = document(&mut shallow, &bob, secret, 1_705);
        assert_eq!(refused(denied).0.word, core_memory::words::NOT_SHOWN);
        assert!(!cached(&shallow, secret));

        peer.online.store(false, Ordering::SeqCst);
        assert_eq!(text(&mut shallow, 1_800), "sapphire local body");
        peer.online.store(true, Ordering::SeqCst);
        {
            let mut home = peer.home.lock().unwrap();
            prepend(&mut home.gate, &alice, item1, "FOLLOWUP ", 1_900);
            exchange_until_quiet(&mut home.gate, &mut shallow, at(1_910), 16);
        }
        // Disconnect before reading to distinguish a followed edit from another fetch.
        peer.online.store(false, Ordering::SeqCst);
        assert!(text(&mut shallow, 1_920).contains("FOLLOWUP"));
        assert!(!cached(&shallow, item2));

        let query = SearchQuery {
            words: Some("quicksilver".into()),
            vector: None,
            tables: vec![TABLE_ENTITY],
            limit: 10,
            inside: Vec::new(),
        };
        peer.clock_ms.store(2_000, Ordering::SeqCst);
        for (online, ms) in [(true, 2_000), (false, 2_010)] {
            peer.online.store(online, Ordering::SeqCst);
            let (raw, receipt) = done(call(
                &mut shallow,
                &alice,
                memory_verbs::SEARCH,
                plain(&query),
                ms,
            ));
            let hits: Vec<SearchHit> = postcard::from_bytes(&raw).unwrap();
            assert_eq!(receipt.partial, !online);
            if online {
                assert!(hits.iter().any(|h| h.key == entity_key(item2)), "{hits:?}");
            } else {
                assert!(hits.is_empty(), "{hits:?}");
            }
        }
    }

    #[test]
    fn shallow_read_carriage_blocks_log_place_content_and_cross_place_marks() {
        let project = |name: &[u8]| Place {
            project: Axis::One(id(name)),
            ..world()
        };
        let project_a = project(b"project-a");
        let project_b = project(b"project-b");
        let project_a_rel = Place {
            relationship: Axis::One(id(b"rel-in-a")),
            ..project_a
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

        for table in [
            core_memory::shapes::TABLE_MARK,
            core_replica::TABLE_DELETE_MARK,
            core_memory::shapes::TABLE_RECORD,
        ] {
            let key = RowKey::new(table.clone(), b"m".to_vec());
            for (at, admitted) in [
                (project_b, false),
                (world(), false),
                (project_a, true),
                (project_a_rel, true),
            ] {
                assert_eq!(
                    row_admitted_by_carriage(&carriage, &key, &at),
                    admitted,
                    "{table} at {at:?}"
                );
            }
        }
    }
}
