//! A verified wake is an order source, never a task ticket or a launch permit.
use super::{
    Call, GrantSeen, GrantState, answer, build_order, conflict, covers, encode, exact, invalid,
    part, person, place_new, visible_state,
};
use crate::fleet::wake::{INTAKE, RESIDENT, Wake};
use crate::forms::{
    CancelRow, OrderClass, OrderOutcome, OrderRow, PlaceArgs, Wait, WarmInput, Wishes, WorkloadPin,
    WorkloadRow,
};
use crate::forms::{OrderState, OrderStateRow, waits};
use crate::{kinds, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Reach;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Expected, RowKey};
use core_pack_api::{ActInput, Answer, InnerCall};
use serde::{Deserialize, Serialize};

// Guarded talk.wake.read, in postcard order: pack-talk's `GuardedWake` and the `WakeLine` in it,
// field by field. Postcard names no field, so one left out here misreads all that follow it.
// Consume even the outcome references; do not accept a plain WakeLine or an unknown extension
// as a guarded read.
#[derive(Deserialize)]
struct Clock {
    gap_s: u64,
    per_hour: u64,
    deadline_s: u64,
    control: String,
    token: Option<String>,
}

#[derive(Deserialize)]
struct WakePing {
    _turn: Id,
    _author: Id,
    _owner: bool,
    _at: Moment,
}

#[derive(Deserialize)]
struct WakeTurn {
    _turn: Id,
    _thread: Option<Id>,
    _message: Option<Id>,
}

#[derive(Deserialize)]
struct Line {
    _line: String,
    taken: bool,
    _rows: u64,
    takes: u64,
    clock: Option<Clock>,
    _watch_ids: Vec<Id>,
    entry: Option<String>,
    _pings: Vec<WakePing>,
    _turns: Vec<WakeTurn>,
    _stop_turn: Option<Id>,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
struct Route {
    room: Id,
    lead: Id,
    carrier: Id,
    workload: Id,
    authority: Id,
}

type Win = [Id; 5];
#[derive(Deserialize)]
enum Outcome {
    NotSent,
    Ended {
        _started: u64,
        _ended: u64,
        _empty: bool,
        _complete: bool,
        _turn: Option<Id>,
        _repo: Option<String>,
    },
    Unknown,
}

#[derive(Deserialize)]
struct Guarded {
    line: Line,
    route: Route,
    revision: Id,
    admitted: bool,
    active: Option<Win>,
    _complete: Option<(Win, Outcome, Moment)>,
    _failure: Option<(Win, Outcome, Moment)>,
}

impl Guarded {
    fn cutoff(&self, want: &Wake) -> Option<u64> {
        let clock = self.line.clock.as_ref()?;
        let live = self.admitted
            && self.active.is_none()
            && !self.line.taken
            && self.line.takes == want.prior
            && self.revision == want.revision
            && self.line.entry.as_ref().is_none_or(|s| s == &want.entry)
            && clock.gap_s > 0
            && clock.per_hour > 0
            && clock.deadline_s > 0
            && clock.control == want.control
            && clock.token.as_ref() == Some(&want.token);
        live.then_some(clock.deadline_s)?.checked_mul(1000)
    }
}

fn read(call: &Call, place: Place, verb: Name, args: Vec<u8>) -> Result<Vec<u8>, Refusal> {
    let input = ActInput {
        args,
        place: call.own.then_some(place),
        ..Default::default()
    };
    match call.core.call_verb(&verb, &input.encode()) {
        InnerCall::Done(bytes) => Ok(bytes),
        _ => Err(invalid()),
    }
}

fn guarded(call: &Call, place: Place, want: &Wake) -> Result<Guarded, Refusal> {
    let args = encode(&(want.room, want.lead, None::<u32>, None::<String>, *b"seat"));
    exact(&read(call, place, Name::new("talk.wake.read"), args)?)
}

fn standing(call: &Call, place: Place, route: &Route) -> Result<bool, Refusal> {
    let bytes = read(call, place, Name::new("grant.show"), encode(&()))?;
    let (grants, _) =
        postcard::take_from_bytes::<Vec<(GrantSeen, GrantState)>>(&bytes).map_err(|_| invalid())?;
    let power = &verbs::ORDER_PLACE_BOUND;
    Ok(grants.iter().any(|(g, state)| {
        *state == GrantState::Standing
            && g.id == route.authority
            && g.holder.person_id() == Some(route.carrier)
            && g.reach == Reach::At(place)
            && g.kind.is_ordinary()
            && g.kind.ends().is_none_or(|end| end > call.cx.at)
            && g.powers.contains(power)
            && !g
                .narrowings
                .iter()
                .any(|(at, removed)| covers(*at, &place) && removed.contains(power))
    }))
}

fn valid_entry(entry: &str) -> bool {
    let mut chars = entry.bytes();
    chars.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && chars.all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn revision(text: &str) -> bool {
    matches!(text.len(), 40 | 64 | 66)
        && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn template(pin: &WorkloadPin, want: &Wake, cutoff: u64) -> Result<PlaceArgs, Refusal> {
    let (entry, tree, toolchain, _epoch): (String, String, String, Id) = exact(&pin.spec)?;
    let [kit] = pin.request.tools.as_slice() else {
        return Err(invalid());
    };
    let approved = kit.name == "resident-kit"
        && kit.version == entry
        && entry == want.entry
        && valid_entry(&entry)
        && revision(&tree)
        && revision(&toolchain);
    if !approved
        || pin.scope_form != RESIDENT
        || !pin.request.devices.is_empty()
        || !pin.args.is_empty()
        || pin.resumable
        || pin.retry_safe
    {
        return Err(invalid());
    }
    let warm = [tree, toolchain]
        .into_iter()
        .map(|name| WarmInput {
            name,
            is_cache: true,
        })
        .collect();
    Ok(PlaceArgs {
        workload: want.workload,
        request: None,
        cutoff_ms: Some(cutoff),
        limits: Default::default(),
        wishes: Wishes {
            role: "agents".into(),
            machine: None,
            warm,
        },
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: Vec::new(),
        rent_from: None,
        after: None,
        output_to: None,
    })
}

/// The first due identity and its return route stay fixed. The comparison for
/// a future Claim advances on an authenticated reread, never on a wait tick.
#[derive(Serialize, Deserialize)]
struct Intake {
    source: String,
    route: Route,
    pending: Wake,
    selector: Option<String>,
}

// The generation index holds only an id, like a ticket reservation. The
// return facts live under <order>/ and are erased with the order. Only a
// change of signed binding, stop revision, or deadline cutoff can name a
// replacement.
fn generation(place: Place, prior: u64) -> RowKey {
    let id = Id::of(
        purposes::WAKE_ORDER,
        &[&encode(&place), &prior.to_be_bytes()],
    );
    RowKey::by_id(INTAKE, id)
}

fn order_id(slot: &RowKey, want: &Wake, cutoff_ms: u64) -> Id {
    Id::of(
        purposes::WAKE_ORDER,
        &[
            &slot.key,
            &want.revision.to_stored(),
            want.control.as_bytes(),
            &cutoff_ms.to_be_bytes(),
        ],
    )
}

/// Returns `None` if `id` is not a wake order, or `Some(allowed)` if it is.
pub(super) fn can_access(call: &Call, id: Id) -> Result<Option<bool>, Refusal> {
    let Some(row) = call.view.get(&part(INTAKE, id, &[])) else {
        return Ok(None);
    };
    if call.own {
        return Ok(Some(true));
    }
    if call.cx.actor == call.cx.for_whom && call.cx.actor_is_owner(&call.core.owners()?) {
        return Ok(Some(true));
    }
    let Ok(caller) = person(call) else {
        return Ok(Some(false));
    };
    if row.kind != INTAKE || !row.place.is_inside(&call.cx.place) {
        return Ok(Some(false));
    }
    let Ok(intake) = row.read_in_form::<Intake>() else {
        return Ok(Some(false));
    };
    Ok(Some(
        row.stamp.who == intake.route.carrier
            && (caller == intake.route.carrier || caller == intake.route.lead),
    ))
}

fn verify(call: &Call, want: &Wake) -> Result<(Guarded, u64), Refusal> {
    let place = call.cx.place;
    if call.core.called_by_a_body()
        || call.core.carry_session().is_some()
        || place != Place::whole_world(place.world)
    {
        return Err(invalid());
    }
    let caller = person(call)?;
    let seen = guarded(call, place, want)?;
    let route = &seen.route;
    if route.carrier != caller
        || route.lead != want.lead
        || route.room != want.room
        || route.workload != want.workload
        || !standing(call, place, route)?
    {
        return Err(invalid());
    }
    call.core.expect_grants(&[route.authority])?;
    let cutoff = seen.cutoff(want).ok_or_else(invalid)?;
    Ok((seen, cutoff))
}

pub(super) fn enqueue(call: &Call, want: Wake) -> Result<Answer, Refusal> {
    let (seen, cutoff) = verify(call, &want)?;
    let pin_key = RowKey::by_id(kinds::WORKLOAD, want.workload);
    let (_, pinned): (_, WorkloadRow) = super::stored_row(call, &pin_key)?;
    if super::super::place_exit::pin_place(call, want.workload, &pinned) != Some(call.cx.place) {
        return Err(invalid());
    }
    let args = template(&pinned.pin, &want, cutoff)?;
    let row = build_order(call, args, pinned, false)?;
    let slot = generation(call.cx.place, want.prior);
    let id = order_id(&slot, &want, cutoff);
    let key = part(INTAKE, id, &[]);
    let mut batch = call.expect_as_read(Batch::new(), pin_key);
    let intake = Intake {
        source: want.token.clone(),
        route: seen.route,
        pending: want,
        selector: seen.line.entry,
    };
    if call.view.get(&slot).is_some() {
        let (_, previous) = super::stored_row::<Id>(call, &slot)?;
        if previous == id {
            return coalesce(call, id, row, intake, call.expect_as_read(batch, slot));
        }
        batch = close_unused(call, batch, &slot, previous)?;
    }
    batch = call.put_as_read(batch, call.draft(slot, &id)?);
    batch = batch
        .expect(key.clone(), Expected::Absent)
        .put(call.draft(key, &intake)?);
    place_new(call, id, row, batch, None)
}

// Never infer no-start from age or from an unanswered placement. Compare
// and close an unassigned open order in the replacement batch. Let the
// ordinary wait fold observe the close even if it precedes its first pass.
fn close_unused(call: &Call, batch: Batch, slot: &RowKey, id: Id) -> Result<Batch, Refusal> {
    let intake = part(INTAKE, id, &[]);
    let (_, old) = super::stored_row::<Intake>(call, &intake)?;
    let order = RowKey::by_id(kinds::ORDER, id);
    let (_, old_order) = super::stored_row::<OrderRow>(call, &order)?;
    let state = part(kinds::ORDER_STATE, id, &[]);
    let (_, mut prior) = super::stored_row::<OrderStateRow>(call, &state)?;
    if !old_order
        .cutoff_ms
        .is_some_and(|c| order_id(slot, &old.pending, c) == id)
        || !call.placements(id).is_empty()
        || !call.attempts(id).is_empty()
    {
        return Err(conflict());
    }
    let open = part(kinds::OPEN, id, &[]);
    let cancel = part(kinds::CANCEL, id, &[]);
    let batch = call.expect_as_read(batch, intake);
    let batch = call.expect_as_read(batch, order);
    match prior.state {
        OrderState::Open { .. } => {
            super::stored_row::<super::OpenRow>(call, &open)?;
            prior.state = OrderState::GivenUp {
                why: words::INVALID_BINDING,
            };
            let batch = call
                .expect_as_read(batch, open.clone())
                .delete(open)
                .expect(cancel, Expected::Absent)
                .expect(super::numbered(kinds::PLACEMENT, id, 1), Expected::Absent)
                .expect(super::numbered(kinds::ATTEMPT, id, 1), Expected::Absent);
            let batch = call.put_as_read(batch, call.draft(state, &prior)?);
            Ok(call.put_as_read(
                batch,
                call.draft(part(waits::CHANGE, id, b"superseded"), &id)?,
            ))
        }
        OrderState::Cancelled => {
            if call.view.get(&open).is_some() {
                return Err(conflict());
            }
            super::stored_row::<CancelRow>(call, &cancel)?;
            let batch = call.expect_as_read(batch, cancel);
            let batch = call.expect_as_read(batch, state);
            Ok(batch
                .expect(open, Expected::Absent)
                .expect(super::numbered(kinds::PLACEMENT, id, 1), Expected::Absent)
                .expect(super::numbered(kinds::ATTEMPT, id, 1), Expected::Absent))
        }
        _ => Err(conflict()),
    }
}

fn coalesce(
    call: &Call,
    id: Id,
    mut row: OrderRow,
    mut next: Intake,
    batch: Batch,
) -> Result<Answer, Refusal> {
    let key = part(INTAKE, id, &[]);
    let order = RowKey::by_id(kinds::ORDER, id);
    let (_, old): (_, Intake) = super::stored_row(call, &key)?;
    let (_, original): (_, OrderRow) = super::stored_row(call, &order)?;
    row.placed_at = original.placed_at;
    let same = old.pending == next.pending && old.selector == next.selector;
    let mut current = old.pending;
    current.token.clone_from(&next.pending.token);
    if original != row || old.route != next.route || current != next.pending {
        return Err(conflict());
    }
    let state = visible_state(call, id).ok_or_else(invalid)?.state;
    let cancelled = matches!(state, OrderState::Cancelled);
    let mut done = answer(&OrderOutcome { order: id, state });
    next.source = old.source;
    let batch = call.expect_as_read(batch, order);
    let batch = call.expect_as_read(batch, part(kinds::ORDER_STATE, id, &[]));
    done.batch = if same || cancelled {
        call.expect_as_read(batch, key)
    } else {
        let open = part(kinds::OPEN, id, &[]);
        super::stored_row::<super::OpenRow>(call, &open)?;
        call.put_as_read(call.expect_as_read(batch, open), call.draft(key, &next)?)
    };
    Ok(done)
}

/// The loop can veto a stale plan, but cannot create or refresh one. Only a
/// fresh issuer call can coalesce a newer token into the existing order.
pub(in super::super) fn current(call: &Call, id: Id, order: &OrderRow) -> bool {
    let Some(row) = call.view.get(&part(INTAKE, id, &[])) else {
        return false;
    };
    let Ok(intake) = row.read_in_form::<Intake>() else {
        return false;
    };
    let place = row.place;
    let want = &intake.pending;
    let slot = generation(place, want.prior);
    if !order
        .cutoff_ms
        .is_some_and(|c| order_id(&slot, want, c) == id)
        || call.row::<Id>(&slot) != Some(id)
        || want.workload != order.workload
        || row.stamp.who != intake.route.carrier
        || (!call.own && place != call.cx.place)
    {
        return false;
    }
    let Ok(seen) = guarded(call, place, want) else {
        return false;
    };
    seen.route == intake.route
        && seen.line.entry == intake.selector
        && seen
            .cutoff(want)
            .is_some_and(|ms| Some(ms) == order.cutoff_ms)
        && standing(call, place, &seen.route).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pack_talk::{forms, placed};
    use proofs_host::seats::id;
    use proptest::prelude::*;

    const WIN: [&str; 5] = ["order", "key", "machine", "generation", "session"];

    fn sample_wake(revision: Id, control: String, prior: u64, token: String) -> Wake {
        Wake {
            room: Id::of(purposes::WAKE_ORDER, &[b"room"]),
            lead: Id::of(purposes::WAKE_ORDER, &[b"lead"]),
            revision,
            control,
            prior,
            token,
            entry: "kit-1".into(),
            workload: Id::of(purposes::WAKE_ORDER, &[b"workload"]),
        }
    }

    fn due_wake() -> Wake {
        sample_wake(id("revision"), "control".into(), 3, "token".into())
    }

    fn win() -> placed::Win {
        let [order, key, machine, generation, session] = WIN.map(id);
        placed::Win {
            order,
            key,
            machine,
            generation,
            session,
        }
    }

    /// The answer pack-talk itself writes when `want` is due: its last fields empty, or all
    /// `filled`. Its own types with every field named, so a field it adds stops this build.
    fn answer_of_talk(
        want: &Wake,
        active: Option<placed::Win>,
        filled: bool,
    ) -> placed::GuardedWake {
        let ping = forms::WakePing {
            turn: id("ping"),
            author: id("peer"),
            owner: true,
            at: Moment(1_700_000_000_000),
        };
        let turn = forms::WakeTurn {
            turn: id("turn"),
            thread: Some(id("thread")),
            message: Some(id("message")),
        };
        let ended = placed::Outcome::Ended {
            started_ms: 1,
            ended_ms: 2,
            empty_tree: true,
            complete: true,
            turn: Some(id("last turn")),
            repo: Some("repo".into()),
        };
        let recorded = |outcome| {
            filled.then_some(placed::OutcomeRef {
                win: win(),
                outcome,
                finished_at: Moment(3),
            })
        };
        placed::GuardedWake {
            line: forms::WakeLine {
                line: "due now: a timer".into(),
                taken: false,
                rows: 7,
                takes: want.prior,
                clock: Some(forms::WakeClock {
                    gap_s: 2,
                    per_hour: 4,
                    deadline_s: 37,
                    stop_revision: want.control.clone(),
                    due_token: Some(want.token.clone()),
                }),
                watch_ids: vec![id("watch")],
                entry: Some(want.entry.clone()),
                pings: filled.then_some(ping).into_iter().collect(),
                turns: filled.then_some(turn).into_iter().collect(),
                stop_turn: filled.then(|| id("stop")),
            },
            binding: placed::Binding {
                room: want.room,
                lead: want.lead,
                carrier: id("carrier"),
                workload: want.workload,
                authority: id("authority"),
            },
            revision: want.revision,
            admitted: active.is_none(),
            active,
            last_complete: recorded(ended),
            last_failure: recorded(placed::Outcome::Unknown),
        }
    }

    #[test]
    fn a_guarded_answer_is_read_whole_with_and_without_pings_turns_and_a_stop() {
        let want = due_wake();
        let route = Route {
            room: want.room,
            lead: want.lead,
            carrier: id("carrier"),
            workload: want.workload,
            authority: id("authority"),
        };
        for filled in [false, true] {
            for active in [None, Some(win())] {
                let free = active.is_none();
                let bytes = encode(&answer_of_talk(&want, active, filled));
                let seen = exact::<Guarded>(&bytes).expect("talk's own answer reads");
                assert!(seen.route == route);
                assert_eq!(seen.revision, want.revision);
                assert_eq!(seen.admitted, free);
                assert_eq!(seen.active, active.map(|_| WIN.map(id)));
                assert_eq!(seen.line.entry.as_ref(), Some(&want.entry));
                assert_eq!(seen.cutoff(&want), free.then_some(37_000));
            }
        }
    }

    #[test]
    fn a_plain_a_cut_and_an_extended_answer_are_refused() {
        let refused = |bytes: &[u8]| {
            let word = exact::<Guarded>(bytes).err().map(|refusal| refusal.word);
            assert_eq!(word, Some(words::INVALID_BINDING), "{} bytes", bytes.len());
        };
        for filled in [false, true] {
            let answer = answer_of_talk(&due_wake(), None, filled);
            refused(&encode(&answer.line));
            let mut bytes = encode(&answer);
            for end in 0..bytes.len() {
                refused(&bytes[..end]);
            }
            bytes.push(0);
            refused(&bytes);
        }
    }

    proptest! {
        #[test]
        fn order_id_distinguishes_cutoff_and_ignores_token(
            world_seed in any::<[u8; 8]>(),
            rev_seed in any::<[u8; 8]>(),
            prior in any::<u64>(),
            control in "[a-f0-9]{0,16}",
            token_a in "[a-z0-9]{1,16}",
            token_b in "[a-z0-9]{1,16}",
            cutoff_a in 1u64..10_000_000u64,
            cutoff_b in 1u64..10_000_000u64,
        ) {
            let slot = generation(
                Place::whole_world(Id::of(purposes::WAKE_ORDER, &[&world_seed])),
                prior,
            );
            let rev = Id::of(purposes::WAKE_ORDER, &[&rev_seed]);
            let want_a = sample_wake(rev, control.clone(), prior, token_a);
            let want_b = sample_wake(rev, control, prior, token_b);
            prop_assert_eq!(order_id(&slot, &want_a, cutoff_a), order_id(&slot, &want_b, cutoff_a));
            if cutoff_a != cutoff_b {
                prop_assert_ne!(order_id(&slot, &want_a, cutoff_a), order_id(&slot, &want_a, cutoff_b));
            }
        }
    }
}
