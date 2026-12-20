//! Guarded placed-wake branch for `talk.wake.read` and `talk.wake.take`:
//! Owner-signed `talk.wake.placement` binding, single-win `talk.wake.slot` fence,
//! expected-version `Claim` / `Finish`, and K1 `gap_s` / `per_hour` accounting.

use super::carrier::{
    self, Control, WakeEval, parse_id_hex, room_duplicated_in_map, verify_owner_revision_for,
};
use super::{Call, done, refuse};
use crate::forms::{End, WakeArgs, WakeMark};
use crate::kept_forms::{turn_of, turn_row_key};
use crate::placed::{
    Action, Binding, Claim, Finish, GuardedWake, Outcome, SlotState, WakeInput, decode_read_args,
    decode_take_args, is_immutable_repo_rev, slot_key,
};
use crate::{keys, kinds, powers, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActInput, Answer};
use std::collections::BTreeMap;

/// Input validation run by the Gate before holding an act (`CompiledBody::reads_input`).
pub(crate) fn reads_input(verb: &Name, input: &[u8]) -> bool {
    if verb != &verbs::READ_LAST_ACTIVITY && verb != &verbs::WAKE_READ && verb != &verbs::WAKE_TAKE
    {
        return true;
    }
    let Ok(frame) = postcard::from_bytes::<ActInput>(input) else {
        return false;
    };
    if verb == &verbs::READ_LAST_ACTIVITY {
        postcard::from_bytes::<crate::forms::ReadLastActivityArgs>(&frame.args).is_ok()
    } else if verb == &verbs::WAKE_READ {
        decode_read_args(&frame.args).is_ok()
    } else {
        decode_take_args(&frame.args).is_ok()
    }
}

/// Resolved `talk.wake.placement` state for the act's exact place.
enum PlacementState {
    Unbound,
    Bound { binding: Binding, revision: Id },
    Invalid(&'static str),
}

struct SlotRow {
    key: RowKey,
    expected: Expected,
    state: SlotState,
    existed: bool,
}

impl SlotRow {
    fn load(call: &Call<'_>, world: Id) -> Result<Self, Refusal> {
        let key = slot_key(world);
        let Some(row) = call.view.get(&key) else {
            return Ok(Self {
                key,
                expected: Expected::Absent,
                state: SlotState::default(),
                existed: false,
            });
        };
        match postcard::take_from_bytes::<SlotState>(&row.body) {
            Ok((state, [])) if row.kind == kinds::WAKE_SLOT => Ok(Self {
                key,
                expected: Expected::Version(row.version()),
                state,
                existed: true,
            }),
            _ => Err(refuse(
                words::INPUT_UNREADABLE,
                "the wake's slot does not read back".into(),
            )),
        }
    }

    fn put(self, place: Place) -> Result<Batch, Refusal> {
        let body = postcard::to_allocvec(&self.state).map_err(|_| {
            refuse(
                words::INPUT_UNREADABLE,
                "the wake's slot does not encode".into(),
            )
        })?;
        Ok(Batch::new()
            .expect(self.key.clone(), self.expected)
            .put(Draft::new(self.key, kinds::WAKE_SLOT, place, body)))
    }
}

fn parse_binding(val: &Value) -> Option<Binding> {
    let map = val.as_map()?;
    if map.len() != 5 {
        return None;
    }
    let field = |k: &str| parse_id_hex(map.get(k)?.as_text()?);
    Some(Binding {
        room: field("room")?,
        lead: field("lead")?,
        carrier: field("carrier")?,
        workload: field("workload")?,
        authority: field("authority")?,
    })
}

fn has_ambiguous_world_key(map: &BTreeMap<String, Value>, world_hex: &str) -> bool {
    map.keys()
        .any(|k| k.as_str() != world_hex && k.trim().eq_ignore_ascii_case(world_hex))
}

fn resolve_placement(call: &Call<'_>) -> PlacementState {
    let Some(effective) = call.cx.settings.get(&keys::WAKE_PLACEMENT) else {
        return PlacementState::Unbound;
    };
    let Some(map) = effective.as_map() else {
        return PlacementState::Invalid("talk.wake.placement is not a map");
    };
    if map.is_empty() {
        return PlacementState::Unbound;
    }
    let place = call.cx.place;
    if place != Place::whole_world(place.world) {
        return PlacementState::Unbound;
    }
    let world_hex = place.world.to_hex();
    if has_ambiguous_world_key(map, &world_hex) {
        return PlacementState::Invalid("ambiguous world key in talk.wake.placement");
    }
    let Some(raw_entry) = map.get(&world_hex) else {
        return PlacementState::Unbound;
    };
    validate_entry(call, effective, map, &world_hex, raw_entry)
}

fn validate_entry(
    call: &Call<'_>,
    effective: &Value,
    map: &BTreeMap<String, Value>,
    world_hex: &str,
    raw_entry: &Value,
) -> PlacementState {
    let Some(revision) = verify_owner_revision_for(call, &keys::WAKE_PLACEMENT, effective) else {
        return PlacementState::Invalid(
            "talk.wake.placement lacks settled direct Owner provenance",
        );
    };
    let Some(binding) = parse_binding(raw_entry) else {
        return PlacementState::Invalid("talk.wake.placement entry is malformed");
    };
    let Ok(owners) = call.core.owners() else {
        return PlacementState::Invalid("vault Owners unavailable for talk.wake.placement");
    };
    if room_duplicated_in_map(map, world_hex, binding.room)
        || binding.carrier == binding.lead
        || owners.contains(&binding.carrier)
        || !call.core.room_has_member(binding.room, binding.lead)
        || !call.core.room_has_member(binding.room, binding.carrier)
        || !call
            .core
            .person_has_own_power(binding.carrier, &powers::WAKE_READ)
        || !call
            .core
            .person_has_own_power(binding.carrier, &powers::WAKE_TAKE)
    {
        return PlacementState::Invalid("talk.wake.placement entry fails roster or carrier checks");
    }
    PlacementState::Bound { binding, revision }
}

fn guarded_reader_allowed(call: &Call<'_>, binding: &Binding) -> bool {
    if call.cx.for_whom != call.cx.actor {
        return false;
    }
    if call.cx.actor.person_id() == Some(binding.carrier) {
        return true;
    }
    if call
        .core
        .owners()
        .is_ok_and(|owners| call.cx.actor_is_owner(&owners))
    {
        return true;
    }
    call.core.called_by_a_body() && call.cx.actor.kind == HolderKind::Pack
}

fn direct_carrier_allowed(call: &Call<'_>, binding: &Binding) -> Result<(), Refusal> {
    if call.core.called_by_a_body() || call.core.carry_session().is_some() {
        return Err(refuse(
            words::SHAPE_REFUSED,
            "guarded talk.wake.take cannot be called nested or through a carry session".into(),
        ));
    }
    if call.cx.for_whom != call.cx.actor || call.cx.actor.person_id() != Some(binding.carrier) {
        return Err(refuse(
            words::SHAPE_REFUSED,
            "only the bound issuing carrier may perform guarded talk.wake.take".into(),
        ));
    }
    Ok(())
}

fn check_bound_target(args: &WakeArgs, binding: &Binding) -> Result<(), Refusal> {
    if args.room != binding.room || args.lead != binding.lead {
        return Err(refuse(
            words::SHAPE_REFUSED,
            "wake target does not match talk.wake.placement binding".into(),
        ));
    }
    Ok(())
}

fn guarded_answer(
    eval: &WakeEval,
    binding: Binding,
    revision: Id,
    slot: &SlotState,
    now_ms: u64,
) -> GuardedWake {
    GuardedWake {
        line: eval.answer.clone(),
        binding,
        revision,
        admitted: matches!(eval.control, Control::Resumed { .. })
            && slot.admitted(eval.answer.clock.as_ref(), now_ms),
        active: slot.active_win(),
        last_complete: slot.last_complete.clone(),
        last_failure: slot.last_failure.clone(),
    }
}

/// Entry point for `talk.wake.read`.
pub(crate) fn read(call: &Call<'_>, raw_args: &[u8]) -> Result<Answer, Refusal> {
    let input =
        decode_read_args(raw_args).map_err(|why| refuse(words::INPUT_UNREADABLE, why.into()))?;
    match input {
        WakeInput::Plain(args) => carrier::wake(call, args, false),
        WakeInput::SeatRead(args) => guarded_read(call, args),
        WakeInput::SeatTake { .. } => Err(refuse(
            words::INPUT_UNREADABLE,
            "talk.wake.read accepts no wake action".into(),
        )),
    }
}

fn guarded_read(call: &Call<'_>, args: WakeArgs) -> Result<Answer, Refusal> {
    let (binding, revision) = match resolve_placement(call) {
        PlacementState::Bound { binding, revision } => (binding, revision),
        PlacementState::Unbound => {
            return Err(refuse(
                words::SHAPE_REFUSED,
                "no talk.wake.placement binding is in force at this place".into(),
            ));
        }
        PlacementState::Invalid(why) => return Err(refuse(words::SHAPE_REFUSED, why.into())),
    };
    check_bound_target(&args, &binding)?;
    if !guarded_reader_allowed(call, &binding) {
        return Err(refuse(
            words::SHAPE_REFUSED,
            "caller is not authorized for guarded talk.wake.read".into(),
        ));
    }
    let eval = carrier::evaluate_wake(call, &args)?;
    let slot = SlotRow::load(call, call.cx.place.world)?;
    let out = guarded_answer(&eval, binding, revision, &slot.state, call.cx.at.0);
    Ok(done(&out, Batch::new()))
}

/// Entry point for `talk.wake.take`.
pub(crate) fn take(call: &Call<'_>, raw_args: &[u8]) -> Result<Answer, Refusal> {
    let input =
        decode_take_args(raw_args).map_err(|why| refuse(words::INPUT_UNREADABLE, why.into()))?;
    match input {
        WakeInput::Plain(args) => plain_take(call, args),
        WakeInput::SeatTake { args, action } => guarded_take(call, args, action),
        WakeInput::SeatRead(_) => Err(refuse(
            words::INPUT_UNREADABLE,
            "guarded talk.wake.take requires an action".into(),
        )),
    }
}

fn check_slot_fence_for_plain_take(call: &Call<'_>, args: &WakeArgs) -> Result<(), Refusal> {
    if call.cx.place != Place::whole_world(call.cx.place.world) {
        return Ok(());
    }
    let slot = SlotRow::load(call, call.cx.place.world)?;
    if slot.state.active.is_some() {
        return Err(refuse(
            words::SHAPE_REFUSED,
            "an unclosed placed wake win fences unguarded talk.wake.take".into(),
        ));
    }
    if !slot.existed {
        return Ok(());
    }
    let eval = carrier::evaluate_wake(call, args)?;
    if let Control::Resumed { clock, .. } = eval.control
        && !slot
            .state
            .allows_start(clock.gap_s, clock.per_hour, call.cx.at.0)
    {
        return Err(refuse(
            words::SHAPE_REFUSED,
            "recent placed wake starts still bound this place".into(),
        ));
    }
    Ok(())
}

fn plain_take(call: &Call<'_>, args: WakeArgs) -> Result<Answer, Refusal> {
    match resolve_placement(call) {
        PlacementState::Bound { .. } => {
            return Err(refuse(
                words::SHAPE_REFUSED,
                "unguarded talk.wake.take is rejected for a placed world".into(),
            ));
        }
        PlacementState::Invalid(why) => {
            return Err(refuse(words::SHAPE_REFUSED, why.into()));
        }
        PlacementState::Unbound => {}
    }
    check_slot_fence_for_plain_take(call, &args)?;
    carrier::wake(call, args, true)
}

fn guarded_take(call: &Call<'_>, args: WakeArgs, action: Action) -> Result<Answer, Refusal> {
    match action {
        Action::Claim(claim) => guarded_claim(call, args, claim),
        Action::Finish(finish) => guarded_finish(call, args, finish),
    }
}

fn guarded_claim(call: &Call<'_>, args: WakeArgs, claim: Claim) -> Result<Answer, Refusal> {
    let (binding, revision) = match resolve_placement(call) {
        PlacementState::Bound { binding, revision } => (binding, revision),
        PlacementState::Unbound => {
            return Err(refuse(
                words::SHAPE_REFUSED,
                "no talk.wake.placement binding is in force at this place".into(),
            ));
        }
        PlacementState::Invalid(why) => return Err(refuse(words::SHAPE_REFUSED, why.into())),
    };
    direct_carrier_allowed(call, &binding)?;
    check_bound_target(&args, &binding)?;

    let mut eval = carrier::evaluate_wake(call, &args)?;
    let mut slot = SlotRow::load(call, call.cx.place.world)?;
    let resume_note_id = check_claim_preconditions(call, &eval, &slot.state, revision, &claim)?;

    let reason = eval
        .due
        .take()
        .ok_or_else(|| refuse(words::SHAPE_REFUSED, "no due wake event to claim".into()))?;
    let next_takes = eval.mark.takes.checked_add(1).ok_or_else(|| {
        refuse(
            words::INPUT_UNREADABLE,
            "the wake's take count would overflow".into(),
        )
    })?;
    eval.answer.line = format!("taken: {reason}");
    eval.answer.taken = true;
    eval.answer.takes = next_takes;
    eval.took.extend(eval.wake_due);
    eval.took.truncate(64);
    let new_mark = WakeMark {
        read_on: eval.read_on,
        wake: eval.wake_due.or(eval.mark.wake),
        took: eval.took,
        by: call.cx.actor.id,
        at: call.cx.at,
        takes: next_takes,
    };
    slot.state
        .record_win(claim.win, call.cx.at, binding, revision);

    let out = GuardedWake {
        line: eval.answer,
        binding,
        revision,
        admitted: false,
        active: Some(claim.win),
        last_complete: slot.state.last_complete.clone(),
        last_failure: slot.state.last_failure.clone(),
    };
    let mut batch = eval
        .target
        .put(call.cx.place, &new_mark)?
        .and(slot.put(call.cx.place)?);
    batch = expect_visible_entity(call, batch, resume_note_id);
    if let Some(wake_id) = eval.wake_due {
        batch = expect_visible_entity(call, batch, wake_id);
    }
    batch = eval.watched.spend(batch);
    Ok(done(&out, batch))
}

fn check_claim_preconditions(
    call: &Call<'_>,
    eval: &WakeEval,
    slot: &SlotState,
    revision: Id,
    claim: &Claim,
) -> Result<Id, Refusal> {
    let Control::Resumed {
        ref clock,
        resume_note,
    } = eval.control
    else {
        return Err(refuse(
            words::SHAPE_REFUSED,
            "place is paused or not enrolled under talk.wake.clock".into(),
        ));
    };
    if claim.place != call.cx.place
        || claim.prior != eval.mark.takes
        || claim.entry.is_some()
        || claim.control != clock.stop_revision
        || claim.revision != revision
        || eval.due.is_none()
        || clock.due_token.as_deref() != Some(claim.token.as_str())
    {
        return Err(refuse(
            words::SHAPE_REFUSED,
            "claim compare does not match live wake state".into(),
        ));
    }
    if !slot.allows_start(clock.gap_s, clock.per_hour, call.cx.at.0) {
        return Err(refuse(
            words::SHAPE_REFUSED,
            "place is busy, inside gap, or at per-hour start cap".into(),
        ));
    }
    Ok(resume_note)
}

fn expect_visible_entity(call: &Call<'_>, batch: Batch, entity: Id) -> Batch {
    let key = RowKey::by_id(TABLE_ENTITY, entity);
    match call.view.get(&key) {
        Some(row) => batch.expect(key, Expected::Version(row.version())),
        None => batch,
    }
}

fn resolve_finish_binding(call: &Call<'_>, slot: &SlotState) -> Result<(Binding, Id), Refusal> {
    match resolve_placement(call) {
        PlacementState::Bound { binding, revision } => Ok((binding, revision)),
        PlacementState::Invalid(why) => Err(refuse(words::SHAPE_REFUSED, why.into())),
        PlacementState::Unbound => match &slot.active {
            Some(active) => Ok((active.binding, active.revision)),
            None => Err(refuse(
                words::SHAPE_REFUSED,
                "no talk.wake.placement binding or active win at this place".into(),
            )),
        },
    }
}

fn guarded_finish(call: &Call<'_>, args: WakeArgs, finish: Finish) -> Result<Answer, Refusal> {
    if call.cx.place != Place::whole_world(call.cx.place.world) {
        return Err(refuse(
            words::SHAPE_REFUSED,
            "guarded talk.wake.take requires a whole-world place".into(),
        ));
    }
    let mut slot = SlotRow::load(call, call.cx.place.world)?;
    let (binding, revision) = resolve_finish_binding(call, &slot.state)?;
    direct_carrier_allowed(call, &binding)?;
    check_bound_target(&args, &binding)?;

    let Some(active) = slot.state.active.clone() else {
        return Err(refuse(
            words::SHAPE_REFUSED,
            "no active win to finish".into(),
        ));
    };
    if active.win != finish.win {
        return Err(refuse(
            words::SHAPE_REFUSED,
            "finish win does not match the active win".into(),
        ));
    }

    match finish.outcome {
        Outcome::NotSent => slot.state.finish_not_sent(finish.win, call.cx.at),
        Outcome::Unknown => slot.state.finish_unknown(finish.win, call.cx.at),
        Outcome::Ended {
            started_ms,
            ended_ms,
            empty_tree,
            complete,
            turn,
            repo,
        } => {
            verify_ended_outcome(
                call,
                &binding,
                started_ms,
                ended_ms,
                complete,
                turn,
                repo.as_deref(),
            )?;
            let outcome = Outcome::Ended {
                started_ms,
                ended_ms,
                empty_tree,
                complete,
                turn,
                repo,
            };
            let reconciled_start = started_ms.max(active.claimed_at.0);
            slot.state.finish_ended(
                finish.win,
                outcome,
                reconciled_start,
                empty_tree,
                complete,
                call.cx.at,
            );
        }
    }

    let eval = carrier::evaluate_wake(call, &args)?;
    let out = guarded_answer(&eval, binding, revision, &slot.state, call.cx.at.0);
    let batch = slot.put(call.cx.place)?;
    Ok(done(&out, batch))
}

#[allow(clippy::too_many_arguments)]
fn verify_ended_outcome(
    call: &Call<'_>,
    binding: &Binding,
    started_ms: u64,
    ended_ms: u64,
    complete: bool,
    turn: Option<Id>,
    repo: Option<&str>,
) -> Result<(), Refusal> {
    if started_ms > ended_ms || ended_ms > call.cx.at.0 {
        return Err(refuse(
            words::SHAPE_REFUSED,
            "finish outcome timestamps are invalid against the issuer clock".into(),
        ));
    }
    if let Some(turn_id) = turn {
        verify_lead_turn(call, binding.room, binding.lead, turn_id, complete)?;
    }
    if let Some(rev) = repo
        && !is_immutable_repo_rev(rev)
    {
        return Err(refuse(
            words::SHAPE_REFUSED,
            "finish repo revision must be an immutable hex commit hash".into(),
        ));
    }
    Ok(())
}

fn verify_lead_turn(
    call: &Call<'_>,
    room: Id,
    lead: Id,
    turn_id: Id,
    complete: bool,
) -> Result<(), Refusal> {
    let key = turn_row_key(room, turn_id);
    let Some(row) = call.view.get(&key) else {
        return Err(refuse(
            words::SHAPE_REFUSED,
            format!(
                "turn {} is not a kept turn in room {}",
                turn_id.to_hex(),
                room.to_hex()
            ),
        ));
    };
    let Some((turn, _, _)) = turn_of(&row) else {
        return Err(refuse(
            words::SHAPE_REFUSED,
            format!(
                "turn {} does not read back as a talk turn",
                turn_id.to_hex()
            ),
        ));
    };
    if row.place != call.cx.place || turn.room != room || turn.author != lead {
        return Err(refuse(
            words::SHAPE_REFUSED,
            format!(
                "turn {} is not a turn of the bound lead in room {}",
                turn_id.to_hex(),
                room.to_hex()
            ),
        ));
    }
    if complete && turn.end != End::Complete {
        return Err(refuse(
            words::SHAPE_REFUSED,
            format!("turn {} is not complete", turn_id.to_hex()),
        ));
    }
    Ok(())
}
