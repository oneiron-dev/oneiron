//! Room-seat guard for declared room bindings (`Declaration::room_bindings`) and bound verbs
//! (`Declaration::bound_verbs`).
//!
//! Enforces the same authority, Delegate Grant, room roster, uniqueness, commit-batch pinning,
//! and one-event-once delivery rules for every pack that declares a room binding, at the three
//! moments of the call path: judgement, before the body, and commit.

use super::{Flight, Judged, Ran, Times, inward, opening};
use crate::Gate;
use crate::judge::{self, ProvedActor};
use crate::types::{Origin, ReadState};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::{GrantId, Holder, OwnerAccess, Reach};
use core_decls::setting::Value;
use core_grant::judge::{is_owner, is_owner_grant};
use core_grant::{Allowed, Giver, GrantState, HolderPerson, RoleTable, Verdict, judge_under};
use core_pack::{Here, RoomSeatVerb, is_reserved};
use core_pack_api::room_binding::{
    Ceiling, EventShape, RoomBindArgs, RoomBindingRow, RoomReadArgs, binding_row_key, words,
};
use core_people::{PersonId, PersonKind, ProofKind};
use core_rows::scope::Place;
use core_rows::store::{Batch, Expected, RowKey, View, Want};
use core_scope::room::{RoomRoster, RoomState};
use std::collections::BTreeSet;

const RELAY_DENIED_WHY: &str = "relay access denied";

#[derive(Clone, Copy)]
struct BindingSpec<'a> {
    kind: &'a Name,
    table: &'a Name,
    conversation_purpose: &'a Name,
}

impl BindingSpec<'_> {
    fn row_key(&self, room: Id, binding: Id) -> RowKey {
        binding_row_key(self.table.clone(), self.conversation_purpose, room, binding)
    }
}

struct BindChecked {
    args: RoomBindArgs,
    ceiling: Ceiling,
    giver: PersonId,
    owner_grant: GrantId,
    room_key: RowKey,
    room_version: Id,
}

struct SeatChecked {
    event: Option<inward::Event>,
    giver: Id,
    grant: GrantId,
    owner_grant: GrantId,
    allowed: Allowed,
    binding_key: RowKey,
    binding_version: Id,
    room_key: RowKey,
    room_version: Id,
}

pub(super) fn denied() -> Refusal {
    Refusal::new(words::RELAY_DENIED, RELAY_DENIED_WHY)
}

fn resolve_binding<'a>(
    read: &'a ReadState,
    binding_kind: &Name,
) -> Result<BindingSpec<'a>, Refusal> {
    let Some(entry) = read.tables.room_bindings.get(binding_kind) else {
        return Err(denied());
    };
    if !matches!(
        read.verbs.here_of(&entry.owner),
        Some(Here::Active | Here::PassedOn)
    ) {
        return Err(denied());
    }
    Ok(BindingSpec {
        kind: &entry.kind,
        table: &entry.table,
        conversation_purpose: &entry.conversation_purpose,
    })
}

pub(super) fn run_body_guarded(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    times: Times,
) -> Result<Ran, Refusal> {
    if let Some(delivery) = check_before_body(gate, read, f, judged)? {
        let ran = super::run_body_with_input(gate, f, judged, times, &delivery.input)?;
        let Ran::Answered(mut out) = ran else {
            return Err(denied());
        };
        let guard = delivery.remember(&out.output, &out.batch)?;
        out.bound = out.bound.and(guard);
        return Ok(Ran::Answered(out));
    }
    super::run_body(gate, f, judged, times)
}

pub(super) fn judge_again_for_commit(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    owner_used: Option<OwnerAccess>,
    used_once: Option<core_checkin::AskId>,
    body_batch: &Batch,
) -> Result<(Allowed, Vec<Id>, Batch, Option<Batch>), Refusal> {
    match &f.row.entry.room_seat {
        None => {
            opening::resume::judge_again_for_commit_bound(read, f, judged, owner_used, used_once)
        }
        Some(RoomSeatVerb::Bind {
            kind,
            table,
            conversation_purpose,
        }) => {
            let (allowed, under, owner_pins, once_spend) =
                opening::resume::judge_again_for_commit_bound(
                    read, f, judged, owner_used, used_once,
                )?;
            let spec = BindingSpec {
                kind,
                table,
                conversation_purpose,
            };
            let (allowed, under, seat_pins) =
                check_at_commit(read, f, judged, spec, allowed, under, body_batch)?;
            Ok((allowed, under, owner_pins.and(seat_pins), once_spend))
        }
        Some(RoomSeatVerb::Bound {
            binding_kind,
            event,
        }) => {
            // Re-check the bound seat first so a seat Grant ended between judgement and commit
            // always answers `relay.denied` rather than leaking a generic power refusal.
            let spec = resolve_binding(read, binding_kind)?;
            let checked = check_seat(gate, read, f, judged, spec, *event)?;
            if checked.event.is_none() && !body_batch.wants.is_empty() {
                return Err(denied());
            }
            let (_, _, owner_pins, once_spend) = opening::resume::judge_again_for_commit_bound(
                read, f, judged, owner_used, used_once,
            )?;
            let seat_pins = pin_rows(
                read,
                &[checked.grant.0, checked.owner_grant.0],
                &[
                    (checked.room_key, checked.room_version),
                    (checked.binding_key, checked.binding_version),
                ],
            );
            Ok((
                checked.allowed,
                vec![checked.grant.0],
                owner_pins.and(seat_pins),
                once_spend,
            ))
        }
    }
}

pub(super) fn check_in_judge_flight(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &mut Judged,
) -> Result<(), Refusal> {
    let Some(seat) = &f.row.entry.room_seat else {
        return Ok(());
    };
    match seat {
        RoomSeatVerb::Bind {
            kind,
            table,
            conversation_purpose,
        } => {
            let spec = BindingSpec {
                kind,
                table,
                conversation_purpose,
            };
            check_bind(read, f, judged, spec).map(|_| ())
        }
        RoomSeatVerb::Bound {
            binding_kind,
            event,
        } => {
            let spec = resolve_binding(read, binding_kind)?;
            let checked = check_seat(gate, read, f, judged, spec, *event)?;
            judged.power.allowed = checked.allowed;
            Ok(())
        }
    }
}

fn check_before_body(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
) -> Result<Option<inward::Delivery>, Refusal> {
    let Some(seat) = &f.row.entry.room_seat else {
        return Ok(None);
    };
    match seat {
        RoomSeatVerb::Bind {
            kind,
            table,
            conversation_purpose,
        } => {
            let spec = BindingSpec {
                kind,
                table,
                conversation_purpose,
            };
            check_bind(read, f, judged, spec)?;
            Ok(None)
        }
        RoomSeatVerb::Bound {
            binding_kind,
            event,
        } => {
            let spec = resolve_binding(read, binding_kind)?;
            let checked = check_seat(gate, read, f, judged, spec, *event)?;
            checked
                .event
                .map(|event| {
                    inward::Delivery::prepare(read, judged, event, checked.giver, checked.grant.0)
                })
                .transpose()
        }
    }
}

fn check_at_commit(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    spec: BindingSpec<'_>,
    allowed: Allowed,
    under: Vec<Id>,
    body_batch: &Batch,
) -> Result<(Allowed, Vec<Id>, Batch), Refusal> {
    let checked = check_bind(read, f, judged, spec)?;
    check_bind_batch(&checked, spec, judged.input.place, body_batch)?;
    let pins = pin_rows(
        read,
        &[checked.args.grant, checked.owner_grant.0],
        &[(checked.room_key, checked.room_version)],
    );
    Ok((allowed, under, pins))
}

fn pin_rows(read: &ReadState, grants: &[Id], rows: &[(RowKey, Id)]) -> Batch {
    let mut batch = Batch::new();
    for &grant_id in grants {
        let key = RowKey::by_id(core_grant::rows::TABLE_GRANT, grant_id);
        if let Some(row) = read.snapshot.get(&key) {
            batch = batch.expect(key, Expected::Version(row.version()));
        }
    }
    for (key, version) in rows {
        batch = batch.expect(key.clone(), Expected::Version(*version));
    }
    batch
}

fn check_bind(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    spec: BindingSpec<'_>,
) -> Result<BindChecked, Refusal> {
    if !read.copy.joined || !matches!(f.origin, Origin::Host) {
        return Err(denied());
    }
    if !judge::proved_owner(read, &f.actor) {
        return Err(denied());
    }
    let ProvedActor::Person(proved) = &f.actor else {
        return Err(denied());
    };
    let holder = Holder::person(proved.person);
    if judged.for_whom != holder || judged.power.holders != [holder] {
        return Err(denied());
    }
    if let ProofKind::Key { key, .. } = proved.kind
        && read.folded.people.person_of_key(&key) != Some(proved.person)
    {
        return Err(denied());
    }
    let Ok((args, tail)) = postcard::take_from_bytes::<RoomBindArgs>(&judged.input.args) else {
        return Err(denied());
    };
    let Some(ceiling) = Ceiling::from_tail(tail) else {
        return Err(denied());
    };
    if args.route.trim().is_empty() {
        return Err(denied());
    }
    let (relay_pid, owner_grant, _) = validate_grant(
        read,
        spec.kind,
        args.grant,
        judged.input.place,
        proved.person,
        None,
    )?;
    let giver_id = proved.person.0;
    let relay_id = relay_pid.0;
    let lead_id = args.lead;
    if lead_id == relay_id
        || lead_id == giver_id
        || relay_id == giver_id
        || !read.folded.people.is_in(&PersonId(lead_id))
    {
        return Err(denied());
    }
    let (room_key, room_version) = check_room_roster(
        read,
        args.room,
        judged.input.place,
        &[relay_id, lead_id, giver_id],
    )?;
    check_unique_live_binding(read, spec, args.grant, &args.route)?;
    Ok(BindChecked {
        args,
        ceiling,
        giver: proved.person,
        owner_grant,
        room_key,
        room_version,
    })
}

fn check_bind_batch(
    checked: &BindChecked,
    spec: BindingSpec<'_>,
    place: Place,
    body_batch: &Batch,
) -> Result<(), Refusal> {
    let [Want::Put(draft)] = body_batch.wants.as_slice() else {
        return Err(denied());
    };
    if draft.kind != *spec.kind || draft.place != place {
        return Err(denied());
    }
    // A row written now always holds its ceiling, the default too.
    let Some(row) = RoomBindingRow::decode_new(&draft.body) else {
        return Err(denied());
    };
    let stored = &row.binding;
    let matches = row.ceiling == checked.ceiling
        && stored.grant == checked.args.grant
        && stored.room == checked.args.room
        && stored.lead == checked.args.lead
        && stored.giver == checked.giver.0
        && stored.place == place
        && stored.route == checked.args.route
        && draft.key == spec.row_key(checked.args.room, stored.binding);
    if !matches {
        return Err(denied());
    }
    Ok(())
}

fn target(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    event_shape: Option<EventShape>,
) -> Result<(Id, Id, Option<inward::Event>), Refusal> {
    if let Some(shape) = event_shape {
        if f.input_by_a_pack() || !crate::tick::due::home_in_force(gate, &read.snapshot) {
            return Err(denied());
        }
        let event = inward::Event::read(judged, shape)?;
        return Ok((event.room, event.binding, Some(event)));
    }
    let Ok((args, [])) = postcard::take_from_bytes::<RoomReadArgs>(&judged.input.args) else {
        return Err(denied());
    };
    Ok((args.room, args.binding, None))
}

fn check_seat(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    spec: BindingSpec<'_>,
    event_shape: Option<EventShape>,
) -> Result<SeatChecked, Refusal> {
    if !read.copy.joined || !matches!(f.origin, Origin::Host) {
        return Err(denied());
    }
    let ProvedActor::Person(proved) = &f.actor else {
        return Err(denied());
    };
    let holder = Holder::person(proved.person);
    if judged.for_whom != holder || judged.power.holders != [holder] {
        return Err(denied());
    }
    let ProofKind::Key { key, .. } = proved.kind else {
        return Err(denied());
    };
    if read.folded.people.person_of_key(&key) != Some(proved.person)
        || !read.folded.people.is_in(&proved.person)
        || read.folded.people.kind(&proved.person) != Some(PersonKind::Agent)
        || is_owner(proved.person, &read.folded.grant, &read.folded.people)
    {
        return Err(denied());
    }
    let (room, named, event) = target(gate, read, f, judged, event_shape)?;
    let binding_key = spec.row_key(room, named);
    let Some(row) = read.snapshot.get(&binding_key) else {
        return Err(denied());
    };
    if row.kind != *spec.kind || row.place != judged.input.place {
        return Err(denied());
    }
    let Some(decoded) = RoomBindingRow::decode(&row.body) else {
        return Err(denied());
    };
    let binding = decoded.binding;
    if binding.binding != named
        || binding.room != room
        || event.as_ref().is_some_and(|e| e.route() != binding.route)
        || binding.place != judged.input.place
        || binding.route.trim().is_empty()
    {
        return Err(denied());
    }
    let (relay_pid, owner_grant, allowed) = validate_grant(
        read,
        spec.kind,
        binding.grant,
        binding.place,
        PersonId(binding.giver),
        Some(&judged.verb.power),
    )?;
    if relay_pid != proved.person {
        return Err(denied());
    }
    if binding.lead == relay_pid.0
        || binding.lead == binding.giver
        || relay_pid.0 == binding.giver
        || !read.folded.people.is_in(&PersonId(binding.lead))
    {
        return Err(denied());
    }
    let (room_key, room_version) = check_room_roster(
        read,
        binding.room,
        binding.place,
        &[relay_pid.0, binding.lead, binding.giver],
    )?;
    Ok(SeatChecked {
        event,
        giver: binding.giver,
        grant: GrantId(binding.grant),
        owner_grant,
        allowed,
        binding_key,
        binding_version: row.version(),
        room_key,
        room_version,
    })
}

fn is_bound_to(room_seat: &Option<RoomSeatVerb>, binding_kind: &Name) -> bool {
    matches!(
        room_seat,
        Some(RoomSeatVerb::Bound { binding_kind: kind, .. }) if kind == binding_kind
    )
}

fn power_used_outside_binding(read: &ReadState, binding_kind: &Name, power: &Name) -> bool {
    read.verbs.iter().any(|row| {
        &row.entry.decl.power == power && !is_bound_to(&row.entry.room_seat, binding_kind)
    }) || read
        .tables
        .verbs
        .iter()
        .any(|d| &d.what.decl.power == power && !is_bound_to(&d.what.room_seat, binding_kind))
}

fn bound_powers(read: &ReadState, binding_kind: &Name) -> BTreeSet<Name> {
    let mut candidates: BTreeSet<&Name> = read
        .verbs
        .iter()
        .filter(|row| {
            !is_reserved(&row.entry.decl.power) && is_bound_to(&row.entry.room_seat, binding_kind)
        })
        .map(|row| &row.entry.decl.power)
        .collect();
    candidates.retain(|power| !power_used_outside_binding(read, binding_kind, power));
    candidates.into_iter().cloned().collect()
}

fn power_declared_in_tables(read: &ReadState, power: &Name) -> bool {
    read.tables
        .verbs
        .iter()
        .any(|d| &d.what.decl.power == power)
}

fn power_declared_for_binding_in_tables(
    read: &ReadState,
    binding_kind: &Name,
    power: &Name,
) -> bool {
    if is_reserved(power) {
        return false;
    }
    let mut found_bound = false;
    for d in read.tables.verbs.iter() {
        if &d.what.decl.power != power {
            continue;
        }
        if !is_bound_to(&d.what.room_seat, binding_kind) {
            return false;
        }
        found_bound = true;
    }
    found_bound
        && !read.verbs.iter().any(|row| {
            &row.entry.decl.power == power && !is_bound_to(&row.entry.room_seat, binding_kind)
        })
}

fn power_was_bound_in_decl(
    decl: &core_pack::Declaration,
    binding_kind: &Name,
    power: &Name,
) -> bool {
    if is_reserved(power) {
        return false;
    }
    let mut found_bound = false;
    for verb in &decl.verbs {
        if &verb.power != power {
            continue;
        }
        let bound_to_kind = decl
            .bound_verbs
            .iter()
            .any(|bv| bv.verb == verb.name && &bv.binding_kind == binding_kind);
        if !bound_to_kind {
            return false;
        }
        found_bound = true;
    }
    found_bound
}

fn power_was_bound_for_removed_pack(
    read: &ReadState,
    pack: &Name,
    binding_kind: &Name,
    power: &Name,
) -> bool {
    if power_declared_for_binding_in_tables(read, binding_kind, power) {
        return true;
    }
    if power_declared_in_tables(read, power)
        || power_used_outside_binding(read, binding_kind, power)
    {
        return false;
    }
    let Ok(Some((_, row))) = core_pack::read_row(&read.snapshot, pack) else {
        return false;
    };
    let Some(pin) = row.pin_in_force() else {
        return false;
    };
    let Ok(decl) = row.declaration(&pin.hash) else {
        return false;
    };
    power_was_bound_in_decl(&decl, binding_kind, power)
}

fn check_grant_powers(
    read: &ReadState,
    binding_kind: &Name,
    grant: &core_grant::Grant,
    for_bind: bool,
) -> Result<BTreeSet<Name>, Refusal> {
    if grant.powers.is_empty() {
        return Err(denied());
    }
    let allowed = bound_powers(read, binding_kind);
    let mut has_live = false;
    for power in &grant.powers {
        if is_reserved(power) {
            return Err(denied());
        }
        if allowed.contains(power) {
            has_live = true;
            continue;
        }
        if for_bind {
            return Err(denied());
        }
        match read.verbs.owner_here(power) {
            // A power of a pack removed or switched off after the seat was bound counts for nothing
            // without ending the seat for its remaining live bound powers, provided the power was
            // exclusively bound to this binding kind. Any unknown, uninstalled, or non-bound power
            // is refused.
            Some((pack, Here::Removed))
                if power_was_bound_for_removed_pack(read, pack, binding_kind, power) => {}
            Some((_, Here::Off))
                if power_declared_for_binding_in_tables(read, binding_kind, power) => {}
            None if power_declared_for_binding_in_tables(read, binding_kind, power) => {}
            _ => return Err(denied()),
        }
    }
    if !has_live {
        return Err(denied());
    }
    Ok(allowed)
}

fn validate_grant(
    read: &ReadState,
    binding_kind: &Name,
    grant_id: Id,
    place: Place,
    expected_giver: PersonId,
    required_power: Option<&Name>,
) -> Result<(PersonId, GrantId, Allowed), Refusal> {
    let Some((grant, state)) = read.folded.grant.grant(&GrantId(grant_id)) else {
        return Err(denied());
    };
    if state != GrantState::Standing {
        return Err(denied());
    }
    let Some(relay_pid) = grant.holder.as_person() else {
        return Err(denied());
    };
    if !read.folded.people.is_in(&relay_pid)
        || read.folded.people.kind(&relay_pid) != Some(PersonKind::Agent)
        || is_owner(relay_pid, &read.folded.grant, &read.folded.people)
        || !read
            .folded
            .grant
            .standing_of(&grant.holder)
            .iter()
            .any(|g| g.id == grant.id)
    {
        return Err(denied());
    }
    if grant.role.is_some()
        || !grant.kind.is_delegate()
        || !grant
            .kind
            .ends()
            .is_some_and(|ends| ends > read.times.authority)
        || grant.giver != Giver::Person(expected_giver)
        || !is_owner(expected_giver, &read.folded.grant, &read.folded.people)
        || grant.reach != Reach::At(place)
    {
        return Err(denied());
    }
    let Some(parent) = grant.parent else {
        return Err(denied());
    };
    let parent_ok = read.folded.grant.grant(&parent).is_some_and(|(pg, ps)| {
        ps == GrantState::Standing
            && pg.holder == Holder::person(expected_giver)
            && is_owner_grant(pg)
    });
    if !parent_ok {
        return Err(denied());
    }
    let allowed_powers = check_grant_powers(read, binding_kind, grant, required_power.is_none())?;
    let chain = judge::parent_chain_of(read, &place).map_err(|_| denied())?;
    let pause_after = pause_after_in_force(read, &chain);
    core_grant::access::paused(
        grant,
        core_grant::access::last_use_of(&read.snapshot, &grant.id),
        &pause_after,
        &read.folded.people,
        read.times.recording,
    )
    .map_err(|_| denied())?;
    let role_table = role_table_in_force(read, &chain);
    let allowed = judge_grant_power(
        read,
        grant,
        place,
        &chain,
        &role_table,
        &allowed_powers,
        required_power,
    )?;
    Ok((relay_pid, parent, allowed))
}

fn judge_grant_power(
    read: &ReadState,
    grant: &core_grant::Grant,
    place: Place,
    chain: &core_scope::ParentChain,
    role_table: &Result<RoleTable, Refusal>,
    allowed_powers: &BTreeSet<Name>,
    required_power: Option<&Name>,
) -> Result<Allowed, Refusal> {
    let reach = Reach::At(place);
    if let Some(power) = required_power {
        if !grant.powers.contains(power) || !allowed_powers.contains(power) {
            return Err(denied());
        }
        return match judge_under(
            grant.id,
            &grant.holder,
            power,
            &reach,
            &read.folded.grant,
            role_table.as_ref(),
            &read.folded.people,
            chain,
            read.times.authority,
        ) {
            Verdict::Yes(allowed) => Ok(allowed),
            Verdict::No(_) => Err(denied()),
        };
    }
    grant
        .powers
        .iter()
        .filter(|power| allowed_powers.contains(*power))
        .find_map(|power| {
            match judge_under(
                grant.id,
                &grant.holder,
                power,
                &reach,
                &read.folded.grant,
                role_table.as_ref(),
                &read.folded.people,
                chain,
                read.times.authority,
            ) {
                Verdict::Yes(allowed) => Some(allowed),
                Verdict::No(_) => None,
            }
        })
        .ok_or_else(denied)
}

fn pause_after_in_force(read: &ReadState, chain: &core_scope::ParentChain) -> Value {
    let key = core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    if read.tables.keys.get(&key).is_none() {
        return Value::Absent;
    }
    let at = core_setting::ReadAt {
        chain: chain.clone(),
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    match core_setting::value_in_force(&read.snapshot, &read.tables.keys, &key, &at) {
        Ok(in_force) => in_force.value,
        Err(_) => Value::Int(0),
    }
}

fn role_table_in_force(
    read: &ReadState,
    chain: &core_scope::ParentChain,
) -> Result<RoleTable, Refusal> {
    let at = core_setting::ReadAt {
        chain: chain.clone(),
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    let value = core_setting::value_in_force(
        &read.snapshot,
        &read.tables.keys,
        &core_grant::KEY_ROLE_TABLE,
        &at,
    )
    .map_err(|_| denied())?
    .value;
    RoleTable::read(&value).map_err(|_| denied())
}

fn check_room_roster(
    read: &ReadState,
    room: Id,
    place: Place,
    members: &[Id],
) -> Result<(RowKey, Id), Refusal> {
    let key = RowKey::by_id(core_scope::TABLE_ROOM, room);
    let Some(row) = read.snapshot.get(&key) else {
        return Err(denied());
    };
    let Ok(roster) = RoomRoster::from_bytes(&row.body) else {
        return Err(denied());
    };
    if *roster.place() != place {
        return Err(denied());
    }
    if !members.iter().all(|member| {
        let pid = core_people::PersonId(*member);
        read.folded.people.is_in(&pid)
            && roster.state_of_with_implicit(
                member,
                core_gate_read::folded::is_house_room_agent(
                    roster.place(),
                    *member,
                    &read.folded.people,
                ),
            ) == RoomState::In
    }) {
        return Err(denied());
    }
    Ok((key, row.version()))
}

fn is_grant_still_live(read: &ReadState, grant_id: Id) -> bool {
    let Some((grant, state)) = read.folded.grant.grant(&GrantId(grant_id)) else {
        return false;
    };
    state == GrantState::Standing
        && read
            .folded
            .grant
            .standing_of(&grant.holder)
            .iter()
            .any(|g| g.id == grant.id)
        && grant
            .kind
            .ends()
            .is_some_and(|ends| ends > read.times.authority)
}

fn check_unique_live_binding(
    read: &ReadState,
    spec: BindingSpec<'_>,
    grant_id: Id,
    route: &str,
) -> Result<(), Refusal> {
    for (_, row) in read.snapshot.scan(spec.table, &[]) {
        if row.kind != *spec.kind {
            continue;
        }
        // Whatever a row ends with, it holds its Grant and its route.
        let Some(existing) = RoomBindingRow::decode_prefix(&row.body) else {
            continue;
        };
        if !is_grant_still_live(read, existing.grant) {
            continue;
        }
        if existing.grant == grant_id || existing.route == route {
            return Err(denied());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folded::Folded;
    use crate::tables::build_tables;
    use crate::tables::tests::{
        apply, core, core_verbs, install_active, n, place, store_with_core,
    };
    use crate::verbs::build_verb_table;
    use core_base::fingerprint::Purpose;
    use core_base::register::RegisterBuilder;
    use core_decls::grant::GrantKind;
    use core_pack_api::room_binding::{BoundVerbDecl, RoomBindingDecl};
    use core_pack_api::{BodyForm, Declaration, EffectDecl, Undo, VerbDecl, Version};
    use core_rows::replica::CopyState;
    use core_rows::scope::Moment;
    use core_rows::store::{KindDecl, Shape};
    use std::sync::Arc;

    fn test_id(label: &[u8]) -> Id {
        Id::of(Purpose::new("room_seat.unit"), &[label])
    }

    fn write_verb(name: &'static str, effect: &'static str) -> VerbDecl {
        VerbDecl::write(
            n(name),
            n(name),
            n(name),
            core_decls::checkin::classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[n(effect)],
        )
    }

    fn read_verb(name: &'static str) -> VerbDecl {
        VerbDecl::read(n(name), n(name), n(name))
    }

    fn porch_decl() -> Declaration {
        let mut d = Declaration::new(n("porch"), Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![
            KindDecl::new(n("porch.binding"), n("porch.binding"), Shape::Table),
            KindDecl::new(n("porch.side"), n("porch.side"), Shape::Table),
        ];
        d.effects = vec![EffectDecl {
            name: n("porch.rows"),
            guarded: false,
        }];
        d.verbs = vec![
            write_verb("porch.bind", "porch.rows"),
            write_verb("porch.side_bind", "porch.rows"),
            read_verb("porch.read"),
            write_verb("porch.say", "porch.rows"),
            write_verb("porch.press", "porch.rows"),
            read_verb("porch.plain"),
        ];
        d.room_bindings = vec![
            RoomBindingDecl {
                kind: n("porch.binding"),
                bind_verb: n("porch.bind"),
                conversation_purpose: n("porch.conversation"),
            },
            RoomBindingDecl {
                kind: n("porch.side"),
                bind_verb: n("porch.side_bind"),
                conversation_purpose: n("porch.conversation"),
            },
        ];
        d.bound_verbs = vec![
            BoundVerbDecl {
                verb: n("porch.read"),
                binding_kind: n("porch.binding"),
                event: None,
            },
            BoundVerbDecl {
                verb: n("porch.say"),
                binding_kind: n("porch.binding"),
                event: Some(EventShape::Text),
            },
            BoundVerbDecl {
                verb: n("porch.press"),
                binding_kind: n("porch.side"),
                event: Some(EventShape::Bare),
            },
        ];
        d.words.error_words = words::ALL.to_vec();
        d
    }

    fn bell_decl() -> Declaration {
        let mut d = Declaration::new(n("bell"), Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: n("bell.rows"),
            guarded: false,
        }];
        d.verbs = vec![
            write_verb("bell.stop", "bell.rows"),
            read_verb("bell.other"),
        ];
        d.bound_verbs = vec![BoundVerbDecl {
            verb: n("bell.stop"),
            binding_kind: n("porch.binding"),
            event: Some(EventShape::Bare),
        }];
        d.words.error_words = vec![words::RELAY_DENIED];
        d
    }

    fn grant_with(powers: &[&'static str]) -> core_grant::Grant {
        core_grant::Grant::new(
            GrantId(test_id(b"grant")),
            Holder::person(PersonId(test_id(b"relay"))),
            None,
            powers.iter().map(|p| n(p)).collect(),
            Reach::At(place()),
            Giver::Person(PersonId(test_id(b"owner"))),
            Some(GrantId(test_id(b"owner-grant"))),
            GrantKind::Delegate {
                ends: Moment(10_000),
            },
        )
    }

    fn read_state_of(store: &core_store::Store, tables: core_pack::Tables) -> ReadState {
        let snap = store.snapshot();
        let verbs = build_verb_table(&tables, &core_verbs(), &[], &snap).expect("verb table");
        ReadState {
            snapshot: snap,
            folded: Folded::empty(),
            tables: Arc::new(tables),
            verbs: Arc::new(verbs),
            copy: CopyState {
                storage: test_id(b"copy"),
                joined: true,
            },
            machine: test_id(b"machine"),
            times: Times {
                recording: Moment(1_000),
                authority: Moment(1_000),
            },
        }
    }

    fn mutate_verbs(
        tables: &core_pack::Tables,
        mut edit: impl FnMut(&Name, &mut core_pack::VerbEntry),
    ) -> core_pack::Tables {
        let mut next = tables.clone();
        let mut reg = RegisterBuilder::new(tables.verbs.list());
        for d in tables.verbs.iter() {
            let mut entry = d.what.clone();
            edit(&d.name, &mut entry);
            reg.declare(&d.owner, d.name.clone(), entry)
                .expect("redeclare verb");
        }
        next.verbs = reg.close();
        next
    }

    #[test]
    fn bound_powers_and_check_grant_powers_enforce_exclusive_binding_and_removed_pack_rules() {
        let (store, mut w) = store_with_core();
        let porch = porch_decl();
        let bell = bell_decl();
        install_active(&store, &mut w, &porch);
        let binding_kind = n("porch.binding");

        // 1. Defense in depth when `Tables` bypasses `core-pack::validate`:
        //    - a bound verb with reserved power `setting.key.porch.risky` is excluded and refused;
        //    - a power shared between a bound verb and an unbound verb (or `Bind` verb, or a verb
        //      bound to another `binding_kind`) is excluded and refused.
        let base_tables =
            build_tables(&core(), &[porch.clone(), bell.clone()], &store.snapshot()).unwrap();

        let reserved_tables = mutate_verbs(&base_tables, |name, entry| {
            if *name == n("porch.say") {
                entry.decl.power = n("setting.key.porch.risky");
            }
        });
        let read_reserved = read_state_of(&store, reserved_tables);
        assert!(
            !bound_powers(&read_reserved, &binding_kind).contains(&n("setting.key.porch.risky"))
        );
        assert!(!power_declared_for_binding_in_tables(
            &read_reserved,
            &binding_kind,
            &n("setting.key.porch.risky"),
        ));
        let reserved_grant = grant_with(&["porch.read", "setting.key.porch.risky"]);
        assert_eq!(
            check_grant_powers(&read_reserved, &binding_kind, &reserved_grant, true)
                .unwrap_err()
                .word,
            words::RELAY_DENIED
        );
        assert_eq!(
            check_grant_powers(&read_reserved, &binding_kind, &reserved_grant, false)
                .unwrap_err()
                .word,
            words::RELAY_DENIED
        );

        // Shared with unbound verb (`porch.plain` shares `porch.read`).
        let shared_unbound_tables = mutate_verbs(&base_tables, |name, entry| {
            if *name == n("porch.plain") {
                entry.decl.power = n("porch.read");
            }
        });
        let read_unbound = read_state_of(&store, shared_unbound_tables);
        assert!(!bound_powers(&read_unbound, &binding_kind).contains(&n("porch.read")));
        assert!(!power_declared_for_binding_in_tables(
            &read_unbound,
            &binding_kind,
            &n("porch.read"),
        ));
        assert_eq!(
            check_grant_powers(
                &read_unbound,
                &binding_kind,
                &grant_with(&["porch.read"]),
                false
            )
            .unwrap_err()
            .word,
            words::RELAY_DENIED
        );

        // Shared with a `Bind` verb (`porch.bind` shares `porch.say`).
        let shared_bind_tables = mutate_verbs(&base_tables, |name, entry| {
            if *name == n("porch.bind") {
                entry.decl.power = n("porch.say");
            }
        });
        let read_bind_share = read_state_of(&store, shared_bind_tables);
        assert!(!bound_powers(&read_bind_share, &binding_kind).contains(&n("porch.say")));
        assert!(!power_declared_for_binding_in_tables(
            &read_bind_share,
            &binding_kind,
            &n("porch.say"),
        ));

        // Shared with a verb bound to a different `binding_kind` (`porch.press` under `porch.side`).
        let shared_cross_tables = mutate_verbs(&base_tables, |name, entry| {
            if *name == n("porch.press") {
                entry.decl.power = n("porch.say");
            }
        });
        let read_cross = read_state_of(&store, shared_cross_tables);
        assert!(!bound_powers(&read_cross, &binding_kind).contains(&n("porch.say")));
        assert!(!power_declared_for_binding_in_tables(
            &read_cross,
            &binding_kind,
            &n("porch.say"),
        ));

        // 2. Uninstalled compiled pack (`bell` is compiled in `tables` but NOT installed in vault):
        //    bind time MUST refuse `[porch.read, bell.stop]`; unknown `[porch.read, wallet.spend]`
        //    is refused at BOTH bind time and call time.
        let read_bell_uninstalled = read_state_of(&store, base_tables.clone());
        assert_eq!(
            check_grant_powers(
                &read_bell_uninstalled,
                &binding_kind,
                &grant_with(&["porch.read", "bell.stop"]),
                true,
            )
            .unwrap_err()
            .word,
            words::RELAY_DENIED
        );
        for for_bind in [true, false] {
            assert_eq!(
                check_grant_powers(
                    &read_bell_uninstalled,
                    &binding_kind,
                    &grant_with(&["porch.read", "wallet.spend"]),
                    for_bind,
                )
                .unwrap_err()
                .word,
                words::RELAY_DENIED
            );
        }

        // 3. Non-compiled pack `bell` installed then removed (`Here::Removed`, not in `tables`):
        //    - existing seat call (`for_bind == false`) survives for `[porch.read, bell.stop]`,
        //      because `bell.stop` was exclusively bound to `porch.binding` in `bell`'s catalogue row;
        //    - bind time (`for_bind == true`) refuses `[porch.read, bell.stop]`;
        //    - unbound `bell.other` and fabricated `bell.ghost` are refused at BOTH bind and call time.
        install_active(&store, &mut w, &bell);
        apply(
            &mut w,
            core_pack::remove(&store.snapshot(), &n("bell"), place()).unwrap(),
        );
        let porch_only_tables =
            build_tables(&core(), std::slice::from_ref(&porch), &store.snapshot()).unwrap();
        let read_bell_removed = read_state_of(&store, porch_only_tables);
        assert_eq!(
            read_bell_removed.verbs.here_of(&n("bell")),
            Some(Here::Removed)
        );
        assert!(
            check_grant_powers(
                &read_bell_removed,
                &binding_kind,
                &grant_with(&["porch.read", "bell.stop"]),
                false,
            )
            .is_ok()
        );
        assert_eq!(
            check_grant_powers(
                &read_bell_removed,
                &binding_kind,
                &grant_with(&["porch.read", "bell.stop"]),
                true,
            )
            .unwrap_err()
            .word,
            words::RELAY_DENIED
        );
        for bad_extra in ["bell.other", "bell.ghost", "wallet.spend"] {
            for for_bind in [true, false] {
                assert_eq!(
                    check_grant_powers(
                        &read_bell_removed,
                        &binding_kind,
                        &grant_with(&["porch.read", bad_extra]),
                        for_bind,
                    )
                    .unwrap_err()
                    .word,
                    words::RELAY_DENIED,
                    "extra={bad_extra} for_bind={for_bind}"
                );
            }
        }
    }
}
