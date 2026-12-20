//! Opening asks are protected even when their local reservation or held act is gone.
//! Start with the ask already selected by Check-in; never search the held table.

use super::{Flight, Judged, ProvedActor, ReadState, show_held};
use crate::call::{FrozenActor, HeldAct, read_held};
use crate::core_body::part_a::pack::opening_control;
use crate::core_body::part_b::checkin::OpenAskSeen;
use crate::kinds::opening::{Binding, join};
use crate::types::{HeldId, Origin};
use core_checkin::{AskRow, AskState, OpenAsk};
use core_decls::grant::owner_open_key;
use core_gate_read::opening::{
    OpeningBinding, OpeningChoice, OpeningRequest, OpeningSource, OpeningTarget, REQUEST_OPENING,
    normalize_reach,
};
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

fn answerer(read: &ReadState, judged: &Judged, ask: &AskRow) -> Option<PersonId> {
    let ProvedActor::Person(p) = &judged.actor else {
        return None;
    };
    if !crate::judge::proved_owner(read, &judged.actor)
        || ask.decides_on != read.machine
        || ask.state == AskState::HeldByObjection
        || ask.asker == p.person
        || ask.never_answers.contains(&p.person.0)
        || !ask.reached().contains(&p.person)
    {
        return None;
    }
    Some(p.person)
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

fn request_of(held: &HeldAct) -> Option<OpeningRequest> {
    if held.verb != REQUEST_OPENING {
        return Some(OpeningRequest {
            key: owner_open_key(held.verb.as_str())?,
            requester_reason: String::new(),
            target: Some(OpeningTarget {
                verb: held.verb.clone(),
                frame: held.input.clone(),
            }),
        });
    }
    let (frame, rest) = postcard::take_from_bytes::<ActInput>(&held.input).ok()?;
    if !rest.is_empty() {
        return None;
    }
    let (request, rest) = postcard::take_from_bytes::<OpeningRequest>(&frame.args).ok()?;
    rest.is_empty().then_some(request)
}

fn binding(
    read: &ReadState,
    owner: PersonId,
    ask: &AskRow,
    held: &HeldAct,
) -> Option<OpeningBinding> {
    let mut request = request_of(held)?;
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
    let current = match join(&read.snapshot, &slot) {
        Ok(joined) => joined,
        Err(crate::kinds::opening::Error::Mismatch) if ask.act.reach != reach => join(
            &read.snapshot,
            &Binding {
                reach: ask.act.reach,
                ..slot
            },
        )
        .ok()?,
        Err(_) => return None,
    };
    if current.approval.is_some() {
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
    Some(OpeningBinding {
        vault: read.folded.vault.vault(),
        machine: read.machine,
        ask: ask.id,
        owner,
        owner_kind: read.folded.people.kind(&owner)?,
        requester: ask.asker,
        fork: ask.fork,
        place: held.place,
        reach,
        source: OpeningSource::Direct,
        proposal: held.call,
        request,
        effect: Some(held.effect),
        named,
    })
}

fn local_write(read: &ReadState, binding: &OpeningBinding) -> bool {
    let Some(target) = &binding.request.target else {
        return false;
    };
    let Some(row) = read.verbs.get(&target.verb) else {
        return false;
    };
    row.entry.decl.is_write()
        && !matches!(row.body, crate::verbs::VerbBody::NotHere)
        && opening_control(&read.tables, &row.entry.decl).as_ref() == Some(&binding.request.key)
        && read.folded.machine.everyone_in() == [core_machine::MachineId(read.machine)]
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
    let owner = answerer(read, judged, ask)?;
    let held = matching_held(read, ask, &open)?;
    let binding = binding(read, owner, ask, &held)?;
    let mut preview = binding.preview().ok()?;
    let once = local_write(read, &binding);
    let always = preview.grant_terms.power.is_some()
        && read.folded.people.standing(&ask.asker) != Some(core_people::Standing::Out);
    preview.choices.retain(|answer| {
        open.answer_kinds.contains(&answer.proof)
            && match answer.choice {
                OpeningChoice::ApproveOnce => once,
                OpeningChoice::ApproveAlways => always,
                OpeningChoice::Deny => true,
            }
    });
    preview.warning = "Once permits just this action; Always remains until ended".into();
    let mut seen = OpenAskSeen::from(open);
    show_held(&mut seen, &held);
    seen.opening = Some(preview);
    Some(seen)
}
