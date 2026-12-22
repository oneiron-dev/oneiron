//! Unified preview and slot binding for missing-power asks in `checkin.open_asks` (covering
//! explicit `checkin.request_opening`, direct `held::hold_for_power`, and sole-Owner caller
//! programs in ONE list pass).
//!
//! Start with the ask already selected by Check-in; never scan the held table.

use super::open_asks::show_held;
use super::{Flight, Judged, ProvedActor, ReadState};
use crate::call::held::{self, FrozenActor, HeldAct, read_held};
use crate::core_body::part_a::pack::opening_control;
use crate::core_body::part_b::checkin::OpenAskSeen;
use crate::kinds::opening::{Binding, join};
use crate::types::{HeldId, Origin};
use core_checkin::{AskRow, AskState, AskTo, OpenAsk, ProofKind as CheckinProof, Reply};
use core_decls::grant::{Holder, owner_open_key, powers};
use core_gate_read::opening::{
    OpeningBinding, OpeningRequest, OpeningSource, OpeningTarget, REQUEST_OPENING, normalize_reach,
};
use core_grant::Verdict;
use core_pack_api::ActInput;
use core_people::PersonId;

pub(super) fn self_person(f: &Flight, judged: &Judged) -> bool {
    // The step itself is proved for the carry session's caller alone. A body
    // nested under that forward carries the mark too, but is not the caller.
    let forwarded = matches!(
        &f.origin,
        Origin::Nested { outer, carried: Some(c), .. } if *outer == c.step
    );
    (matches!(judged.actor, ProvedActor::Person(_)) || forwarded)
        && judged.for_whom == judged.actor.holder()
        && judged.power.holders == [judged.for_whom]
}

pub(super) fn direct(f: &Flight, judged: &Judged) -> bool {
    matches!(f.origin, Origin::Host) && self_person(f, judged)
}

/// Exact standing predicate for `pack.list_verbs` marking `checkin.request_opening` (arguments
/// left out): direct live human or agent acting for itself (with bound key when `ProofKind::Key`)
/// at a valid place with a valid role table in force.
pub(super) fn can_request_opening(read: &ReadState, f: &Flight, judged: &Judged) -> bool {
    if !matches!(f.origin, Origin::Host) {
        return false;
    }
    let ProvedActor::Person(proved) = &judged.actor else {
        return false;
    };
    let people = &read.folded.people;
    if !people.is_in(&proved.person)
        || !matches!(
            people.kind(&proved.person),
            Some(core_people::PersonKind::Human | core_people::PersonKind::Agent)
        )
    {
        return false;
    }
    if let core_people::ProofKind::Key { key, .. } = proved.kind
        && people.person_of_key(&key) != Some(proved.person)
    {
        return false;
    }
    let holder = Holder::person(proved.person);
    if judged.for_whom != holder || judged.power.holders != [holder] {
        return false;
    }
    let Ok(chain) = crate::judge::parent_chain_of(read, &f.place) else {
        return false;
    };
    let at = core_setting::ReadAt {
        chain,
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    core_setting::value_in_force(
        &read.snapshot,
        &read.tables.keys,
        &core_grant::KEY_ROLE_TABLE,
        &at,
    )
    .is_ok()
}

fn answerer(
    read: &ReadState,
    judged: &Judged,
    ask: &AskRow,
    requires_owner: bool,
    power: &core_base::register::Name,
) -> Option<PersonId> {
    let ProvedActor::Person(p) = &judged.actor else {
        return None;
    };
    if ask.decides_on != read.machine
        || ask.state == AskState::HeldByObjection
        || ask.asker == p.person
        || ask.never_answers.contains(&p.person.0)
        || !ask.reached().contains(&p.person)
    {
        return None;
    }
    if requires_owner {
        if !crate::judge::proved_owner(read, &judged.actor) {
            return None;
        }
        return Some(p.person);
    }
    if crate::judge::proved_owner(read, &judged.actor) {
        return Some(p.person);
    }
    let chain = crate::judge::parent_chain_of(read, &ask.act.place).ok()?;
    let role_table = crate::judge::role_table_in_force(read, &chain).ok()?;
    let verdict = core_grant::judge(
        &Holder::person(p.person),
        power,
        &normalize_reach(ask.act.reach),
        &read.folded.grant,
        &role_table,
        &read.folded.people,
        &chain,
        read.times.authority,
    );
    matches!(verdict, Verdict::Yes(_)).then_some(p.person)
}

fn matching_held(read: &ReadState, ask: &AskRow, open: &OpenAsk) -> Option<HeldAct> {
    let id = HeldId(open.held_act);
    let (held, _) = read_held(&read.snapshot, &id)?;
    (held.id == id
        && held.ask == open.id
        && held.effect == open.effect
        && held.place == ask.act.place
        && ask.id == open.id
        && matches!(&held.actor, FrozenActor::Person(p) if p.person == ask.asker))
    .then_some(held)
}

pub(crate) fn request_of(held: &HeldAct) -> Option<OpeningRequest> {
    if held.verb == REQUEST_OPENING {
        let (frame, rest) = postcard::take_from_bytes::<ActInput>(&held.input).ok()?;
        if !rest.is_empty() {
            return None;
        }
        let (request, rest) = postcard::take_from_bytes::<OpeningRequest>(&frame.args).ok()?;
        return rest.is_empty().then_some(request);
    }
    if let Some(meta) = held.origin.power_hold_meta() {
        let key = meta
            .legacy_key
            .clone()
            .unwrap_or_else(|| meta.power.clone());
        let target = meta.attached.then(|| OpeningTarget {
            verb: held.verb.clone(),
            frame: held.input.clone(),
        });
        return Some(OpeningRequest {
            key,
            requester_reason: String::new(),
            target,
        });
    }
    Some(OpeningRequest {
        key: owner_open_key(held.verb.as_str())?,
        requester_reason: String::new(),
        target: Some(OpeningTarget {
            verb: held.verb.clone(),
            frame: held.input.clone(),
        }),
    })
}

pub(crate) fn local_slot(
    view: &dyn core_rows::store::View,
    ask: &AskRow,
    held: &HeldAct,
) -> Option<(OpeningRequest, Binding, crate::kinds::opening::Joined)> {
    let request = request_of(held)?;
    let reach = normalize_reach(ask.act.reach);
    let slot = Binding {
        requester: ask.asker,
        key: request.key.clone(),
        reach,
        ask: ask.id,
        held: held.id,
        request: held.request,
        attached: request.target.is_some(),
    };
    // Reservations key the exact reach passed to reserve. At the log place
    // that can be the ask's At(place) or its equivalent Vault spelling.
    match join(view, &slot) {
        Ok(joined) => Some((request, slot, joined)),
        Err(crate::kinds::opening::Error::Mismatch) if ask.act.reach != reach => {
            let alt = Binding {
                reach: ask.act.reach,
                ..slot
            };
            let joined = join(view, &alt).ok()?;
            Some((request, alt, joined))
        }
        Err(_) => None,
    }
}

pub(crate) fn binding_with_slot(
    read: &ReadState,
    owner: PersonId,
    ask: &AskRow,
    held: &HeldAct,
) -> Option<(OpeningBinding, Binding)> {
    binding_with_slot_for(read, owner, ask, held, false)
}

pub(crate) fn binding_with_slot_for(
    read: &ReadState,
    owner: PersonId,
    ask: &AskRow,
    held: &HeldAct,
    allow_settled: bool,
) -> Option<(OpeningBinding, Binding)> {
    let (mut request, slot, current) = local_slot(&read.snapshot, ask, held)?;
    if !allow_settled && current.approval.is_some() {
        return None;
    }
    // Only the current reservation speaks for the requester, never stale frame text.
    request.requester_reason = current.reason.unwrap_or_default();
    let named = held
        .origin
        .named_rows()
        .into_iter()
        .filter_map(|(key, version)| Some((key, version?)))
        .collect();
    let binding = OpeningBinding {
        vault: read.folded.vault.vault(),
        machine: read.machine,
        ask: ask.id,
        owner,
        owner_kind: read.folded.people.kind(&owner)?,
        requester: ask.asker,
        fork: ask.fork,
        place: held.place,
        reach: normalize_reach(ask.act.reach),
        source: held.origin.opening_source(),
        proposal: held.call,
        request,
        effect: Some(held.effect),
        named,
    };
    Some((binding, slot))
}

pub(crate) fn local_write(
    read: &ReadState,
    binding: &OpeningBinding,
    held: Option<&HeldAct>,
    ask: Option<&AskRow>,
) -> bool {
    let Some(target) = &binding.request.target else {
        return false;
    };
    let Some(row) = read.verbs.get(&target.verb) else {
        return false;
    };
    // Compiled pack bodies (`VerbBody::Pack`) return `PackAnswer` and cannot emit authority-log
    // signed acts, so a local `ApproveOnce` always lands their one write. Core bodies
    // (`VerbBody::Core`) can emit signed acts folded under the signer's authority (where a
    // non-Owner's local `ApproveOnce` cannot make the signed act count in the fold); keep
    // `ApproveOnce` for sole-Owner caller-program confirmations where the Owner signs with their
    // own holder key.
    let body_admits_once = match (&row.body, &binding.source) {
        (crate::verbs::VerbBody::Pack(_), _) => true,
        (crate::verbs::VerbBody::Core(_), OpeningSource::Program { .. }) => true,
        (crate::verbs::VerbBody::Core(_), OpeningSource::Direct) => false,
        (crate::verbs::VerbBody::NotHere, _) => false,
    };
    let power_matches = match held
        .zip(ask)
        .and_then(|(h, a)| held::resolve_power_hold(h, a))
    {
        Some(meta) if meta.legacy_key.is_none() => {
            binding.request.key == meta.power && row.entry.decl.power == meta.power
        }
        _ => opening_control(&read.tables, &row.entry.decl).as_ref() == Some(&binding.request.key),
    };
    row.entry.decl.is_write()
        && body_admits_once
        && power_matches
        && read.folded.machine.everyone_in() == [core_machine::MachineId(read.machine)]
}

fn holder_can_give(read: &ReadState, person: PersonId, ask: &AskRow) -> bool {
    if core_grant::judge::is_owner(person, &read.folded.grant, &read.folded.people) {
        return true;
    }
    let Ok(chain) = crate::judge::parent_chain_of(read, &ask.act.place) else {
        return false;
    };
    let Ok(role_table) = crate::judge::role_table_in_force(read, &chain) else {
        return false;
    };
    matches!(
        core_grant::judge(
            &Holder::person(person),
            &powers::GIVE,
            &normalize_reach(ask.act.reach),
            &read.folded.grant,
            &role_table,
            &read.folded.people,
            &chain,
            read.times.authority,
        ),
        Verdict::Yes(_)
    )
}

pub(super) fn seen(
    read: &ReadState,
    judged: &Judged,
    ask: &AskRow,
    open: OpenAsk,
    direct: bool,
) -> Option<OpenAskSeen> {
    if !direct {
        return None;
    }
    if ask.is_program_power_ask() {
        return seen_program(read, judged, ask, open);
    }
    let held = matching_held(read, ask, &open)?;
    let meta = held::resolve_power_hold(&held, ask)?;
    let who = answerer(read, judged, ask, meta.requires_owner(), &meta.power)?;
    let (binding, _) = binding_with_slot(read, who, ask, &held)?;
    let exact_power = meta.legacy_key.is_none().then(|| meta.power.clone());
    let mut preview = binding
        .preview_with(exact_power, ask.is_risky(), None)
        .ok()?;
    let once = local_write(read, &binding, Some(&held), Some(ask));
    let always = preview.grant_terms.power.is_some()
        && read.folded.people.standing(&ask.asker) != Some(core_people::Standing::Out)
        && holder_can_give(read, who, ask);
    preview.choices.retain(|answer| {
        open.answer_kinds.contains(&answer.proof)
            && match answer.choice {
                Reply::ApproveOnce => once,
                Reply::ApproveAlways => always,
                Reply::Deny => true,
                Reply::StopAsking => false,
            }
    });
    let mut seen = OpenAskSeen::from(open);
    show_held(&mut seen, &held);
    seen.risky = ask.is_risky();
    seen.opening = Some(preview);
    Some(seen)
}

fn seen_program(
    read: &ReadState,
    judged: &Judged,
    ask: &AskRow,
    open: OpenAsk,
) -> Option<OpenAskSeen> {
    let ProvedActor::Person(proved) = &judged.actor else {
        return None;
    };
    let owner = proved.person;
    let holder = Holder::person(owner);
    if judged.for_whom != holder
        || judged.power.holders.as_slice() != [holder]
        || !crate::judge::proved_owner(read, &judged.actor)
    {
        return None;
    }
    let owners = core_grant::owners(&read.folded.grant, &read.folded.people);
    if owners.as_slice() != [owner] {
        return None;
    }
    if ask.is_handover()
        || ask.to != AskTo::OwnProof(owner)
        || ask.asker != owner
        || ask.decides_on != read.machine
        || ask.state == AskState::HeldByObjection
        || !ask.reached().contains(&owner)
    {
        return None;
    }
    let held_id = HeldId(open.held_act);
    let (held, _) = read_held(&read.snapshot, &held_id)?;
    let meta = held.origin.program_opening_meta()?;
    let matches = held.id == held_id
        && held.ask == open.id
        && held.effect == open.effect
        && held.place == ask.act.place
        && ask.id == open.id
        && held
            .origin
            .opening_meta()
            .is_some_and(|m| m.program_outer == Some(meta.outer) && !m.reheld_ordinary)
        && matches!(
            &held.actor,
            FrozenActor::Carried { outer, chain }
                if *outer == meta.outer && chain.as_slice() == [holder]
        )
        && !held.actor.thaw().carries_owner_grade();
    if !matches {
        return None;
    }
    let (binding, _) = binding_with_slot(read, owner, ask, &held)?;
    let mut preview = binding.preview_with(None, true, None).ok()?;
    let once = local_write(read, &binding, Some(&held), Some(ask));
    preview.choices.retain(|answer| {
        open.answer_kinds.contains(&answer.proof)
            && answer.proof == CheckinProof::HolderKey
            && match answer.choice {
                Reply::ApproveOnce => once,
                Reply::ApproveAlways | Reply::StopAsking => false,
                Reply::Deny => true,
            }
    });
    let mut item = OpenAskSeen::from(open);
    show_held(&mut item, &held);
    item.risky = true;
    item.opening = Some(preview);
    Some(item)
}
