use super::*;
use core_pack_api::decls::setting::AtPlace;

/// Why a place that `talk.wake.clock` names has no clock. `None`: it has no entry of its own, or
/// one whose values do not hold.
pub(in crate::body) type NoClock = Option<&'static str>;

/// Only the entry of the act's exact place sets its clock.
fn limits(call: &Call<'_>) -> Result<[u64; 3], NoClock> {
    let Some(Value::Map(places)) = call.cx.settings.get(&keys::WAKE_CLOCK) else {
        return Err(None);
    };
    match AtPlace::of(places, &call.cx.place) {
        AtPlace::Nothing => Err(None),
        AtPlace::One(_, entry) => limits_of(entry).ok_or(None),
        AtPlace::Twice => Err(Some("two spellings of this place in talk.wake.clock")),
        AtPlace::Misspelled => Err(Some("a misspelled key of this place in talk.wake.clock")),
    }
}

/// Admission is all or nothing; durations must also fit the recording clock's milliseconds.
fn limits_of(entry: &Value) -> Option<[u64; 3]> {
    let Value::Map(fields) = entry else {
        return None;
    };
    let positive = |key: &str| match fields.get(key)? {
        Value::Int(n) if *n > 0 => u64::try_from(*n).ok(),
        _ => None,
    };
    let gap = positive("gap_s")?;
    let deadline = positive("deadline_s")?;
    gap.checked_mul(1_000)?;
    deadline.checked_mul(1_000)?;
    (fields.len() == 3).then_some([gap, positive("per_hour")?, deadline])
}

fn due_token(wake: Option<Id>, turn: Option<Id>, watch_ids: &[Id]) -> Option<String> {
    const DUE: Purpose = Purpose::new("talk.wake.due");
    let wake = wake.map(|id| id.to_stored());
    let turn = turn.map(|id| id.to_stored());
    let note = wake.as_ref().map_or(&[][..], |bytes| bytes.as_slice());
    let answer = turn.as_ref().map_or(&[][..], |bytes| bytes.as_slice());
    if watch_ids.is_empty() {
        wake.or(turn)?;
        return Some(Id::of(DUE, &[note, answer]).to_hex());
    }
    // Due lists hits in rule order, then by subject. Bind that same list to the claim.
    let hits: Vec<u8> = watch_ids.iter().flat_map(Id::to_stored).collect();
    Some(Id::of(DUE, &[note, answer, &hits]).to_hex())
}

pub(in crate::body) enum Control {
    Manual(NoClock),
    Paused(Option<WakeClock>),
    Resumed { clock: WakeClock, resume_note: Id },
}

impl Control {
    /// The line of an answer and, after it, why the place has no clock.
    pub(super) fn told(&self, line: String) -> String {
        match self {
            Control::Manual(Some(why)) => format!("{line}; no clock: {why}"),
            _ => line,
        }
    }
}

pub(super) fn control(call: &Call<'_>, rows: &mut u64) -> Control {
    let limits = limits(call);
    let notes = tagged(call, "wake-pause", false, rows);
    let Some(note) = notes.first() else {
        return match limits {
            Ok(_) => Control::Paused(None),
            Err(why) => Control::Manual(why),
        };
    };
    // A lookalike blocks an earlier resume but never supplies a clock revision.
    if note.place != call.cx.place || !call.core.wake_pause_current(note.id) {
        return Control::Paused(None);
    }
    if note.title == "paused" {
        // Gate proved a direct Owner pause or a committed relay stop. Both
        // change the revision without authorizing a start or a deadline.
        return Control::Paused(Some(WakeClock {
            gap_s: 0,
            per_hour: 0,
            deadline_s: 0,
            stop_revision: note.id.to_hex(),
            due_token: None,
        }));
    }
    if note.title != "resumed"
        || !call
            .core
            .owners()
            .is_ok_and(|owners| owners.contains(&note.writer))
    {
        return Control::Paused(None);
    }
    let [gap_s, per_hour, deadline_s] = match limits {
        Ok(limits) => limits,
        Err(why) => return Control::Manual(why),
    };
    Control::Resumed {
        clock: WakeClock {
            gap_s,
            per_hour,
            deadline_s,
            stop_revision: note.id.to_hex(),
            due_token: None,
        },
        resume_note: note.id,
    }
}

/// The settle debounce of a room's wake, in milliseconds: `talk.wake.debounce_ms` in force, at most
/// [`crate::WAKE_DEBOUNCE_MAX_MS`]; 0 settles nothing.
fn debounce_ms(call: &Call<'_>) -> u64 {
    call.body
        .int(call.cx, &keys::WAKE_DEBOUNCE_MS)
        .ok()
        .and_then(|ms| u64::try_from(ms).ok())
        .unwrap_or(crate::WAKE_DEBOUNCE_DEFAULT_MS)
        .min(crate::WAKE_DEBOUNCE_MAX_MS)
}

/// When a burst of turns has settled: `debounce` after its newest turn, and never later than
/// [`crate::WAKE_DEBOUNCE_MAX_MS`] after its first, so a room that never falls quiet still wakes its lead.
/// `None`: the burst has settled at `now` (or nothing settles).
pub(in crate::body) fn settles_at(
    first: Moment,
    newest: Moment,
    debounce: u64,
    now: Moment,
) -> Option<u64> {
    if debounce == 0 {
        return None;
    }
    let clamped_first = first.0.min(now.0);
    let clamped_newest = newest.0.min(now.0);
    let at = clamped_newest
        .saturating_add(debounce)
        .min(clamped_first.saturating_add(crate::WAKE_DEBOUNCE_MAX_MS));
    (now.0 < at).then_some(at)
}

fn wake_line(paused: bool, due: Option<&str>, later: Option<(Option<u64>, String)>) -> String {
    match (paused, due, later) {
        (true, _, _) => "paused".into(),
        (_, Some(reason), _) => format!("due now: {reason}"),
        (_, _, Some((Some(at), reason))) => format!("not before {at}: {reason}"),
        (_, _, Some((None, reason))) => format!("on a turn in the room: {reason}"),
        _ => "nothing due".into(),
    }
}

/// Before either kind of mark exists, the move-in notes name ids already taken.
/// The cursor will cover the turns; carry a named timer forward even on a winning take.
fn first_mark(
    call: &Call<'_>,
    newest_wake: Option<Id>,
    rows: &mut u64,
    taken: &mut Vec<Id>,
) -> WakeMark {
    for note in tagged(call, "wake-taken", true, rows) {
        taken.extend(
            text_of(call, note.id)
                .split_whitespace()
                .filter_map(parse_id_hex),
        );
    }
    WakeMark {
        read_on: None,
        wake: newest_wake.filter(|id| taken.contains(id)),
        took: Vec::new(),
        by: call.cx.actor.id,
        at: call.cx.at,
        takes: 0,
    }
}

/// Evaluates only the wake clock/control state for a place without scanning room turns or watches.
pub(in crate::body) fn effective_control(
    call: &Call<'_>,
    args: &WakeArgs,
    rows: &mut u64,
) -> Control {
    let mut control = control(call, rows);
    // An act at a place inside a world is also shown the rooms around it. The place's clock is for
    // the leads of its own room and wakes nobody there.
    if matches!(control, Control::Resumed { .. })
        && call.cx.place != Place::whole_world(call.cx.place.world)
        && !call.core.room_has_member(args.room, args.lead)
    {
        control = Control::Manual(Some("the lead is in no room of this exact place"));
    }
    control
}

pub(in crate::body) fn evaluate_wake(
    call: &Call<'_>,
    args: &WakeArgs,
) -> Result<WakeEval, Refusal> {
    evaluate_wake_with_control(call, args, None)
}

fn evaluate_wake_with_control(
    call: &Call<'_>,
    args: &WakeArgs,
    precomputed: Option<(Control, u64)>,
) -> Result<WakeEval, Refusal> {
    let (mut control, mut rows) = match precomputed {
        Some(pair) => pair,
        None => {
            let mut rows = 0;
            let control = effective_control(call, args, &mut rows);
            (control, rows)
        }
    };
    let newest_wake = tagged(call, "wake", false, &mut rows).into_iter().next();
    let (target, previous, mut prior_tail) = LeadMark::load(call, args)?;
    let page = call.body.page_rows(
        call.cx,
        Some(args.page.unwrap_or(64).max(1)),
        &keys::READ_ROOM_PAGE_MAX,
    )?;
    let mark = previous.unwrap_or_else(|| {
        first_mark(
            call,
            newest_wake.as_ref().map(|w| w.id),
            &mut rows,
            &mut prior_tail.taken_since_cursor,
        )
    });
    prior_tail.taken_since_cursor.sort_unstable();
    prior_tail.taken_since_cursor.dedup();
    let taken =
        |id: Id| mark.wake == Some(id) || prior_tail.taken_since_cursor.binary_search(&id).is_ok();
    let mut room = wake_batch::since(
        call,
        args.room,
        args.lead,
        mark.read_on,
        page,
        taken,
        args.filter.as_ref(),
    )?;
    rows += room.seen as u64;

    // Only this conversation's burst settles; a timer, watch or stop never waits for it.
    let mut later = None;
    let mut settling = false;
    if let (Some(first), Some(last)) = (room.first_at, room.newest_at)
        && let Some(at) = settles_at(first, last, debounce_ms(call), call.cx.at)
    {
        let reason = room.due.take().unwrap_or_default();
        later = Some((Some(at.div_ceil(1_000)), format!("settling, {reason}")));
        settling = true;
    }
    let mut due = room.due.take();
    let mut wake_due = None;
    let mut wake_entry = None;
    if let Some(w) = newest_wake.filter(|w| !taken(w.id)) {
        let at = at_of(&w.title);
        let reason = one_line(&text_of(call, w.id), 160);
        match at {
            Some(at) if at <= call.cx.at.0 / 1_000 => {
                wake_due = Some(w.id);
                wake_entry = wake_entry_from_tags(&w.tags);
                due.get_or_insert_with(|| format!("the wake the lead set: {reason}"));
            }
            // The earlier of a settling burst and the lead's own timer is the one the line names.
            _ => match (&later, at) {
                (Some((Some(settle), _)), Some(at)) if *settle <= at => {}
                (Some((Some(_), _)), None) => {}
                _ => later = Some((at, reason)),
            },
        }
    }
    let planned_tail = room.plan_take(call, args.room, mark.read_on, &prior_tail, settling);
    let newest = room.turns.last().map(|t| t.turn);
    let paused = matches!(control, Control::Paused(_));
    // A watch rule's hits due for this lead, each checked again now; none while paused.
    let watched = super::watch::due(call, args, paused);
    let due = due.or_else(|| watched.reason());
    let watch_ids = watched.ids();
    let clock = match &mut control {
        Control::Resumed { clock, .. } => {
            clock.due_token = due_token(wake_due, newest, &watch_ids);
            Some(clock.clone())
        }
        Control::Paused(clock) => clock.clone(),
        Control::Manual(_) => None,
    };
    let answer = WakeLine {
        line: control.told(wake_line(paused, due.as_deref(), later)),
        taken: false,
        rows: rows + watched.rows,
        takes: mark.takes,
        clock,
        watch_ids,
        entry: (!paused).then_some(wake_entry).flatten(),
        pings: if paused || settling {
            Vec::new()
        } else {
            room.pings
        },
        turns: if paused { Vec::new() } else { room.turns },
        stop_turn: room.stops.last().map(|&(_, id)| id).filter(|_| !paused),
    };
    let prior = CursorState {
        read_on: mark.read_on,
        tail: prior_tail,
    };
    let planned = CursorState {
        read_on: room.read_on,
        tail: planned_tail,
    };
    Ok(WakeEval {
        control,
        target,
        mark,
        prior,
        planned,
        seen: room.seen,
        page,
        evicted_pings: room.evicted_pings,
        due,
        took: room.took,
        wake_due,
        watched,
        answer,
        settling,
    })
}

/// `talk.wake.read` and `talk.wake.take`: shared controls and notes, consumed per lead.
pub(crate) fn wake(call: &Call<'_>, args: WakeArgs, take: bool) -> Result<Answer, Refusal> {
    wake_with_control(call, args, take, None)
}

pub(in crate::body) fn wake_with_control(
    call: &Call<'_>,
    args: WakeArgs,
    take: bool,
    precomputed: Option<(Control, u64)>,
) -> Result<Answer, Refusal> {
    let mut eval = evaluate_wake_with_control(call, &args, precomputed)?;
    if matches!(eval.control, Control::Paused(_)) {
        return Ok(done(&eval.answer, Batch::new()));
    }
    let event = eval.apply_tool_event(call, &args);
    if !take || args.expect_entry != eval.answer.entry {
        return Ok(done(&eval.answer, Batch::new()));
    }
    let reason = eval
        .due
        .take()
        .or_else(|| eval.answer.stop_turn.map(|_| "owner stop".into()));
    if let Some(reason) = reason {
        let (answer, batch) = eval.finish_take(call, &args, reason, event)?;
        Ok(done(&answer, batch))
    } else if !eval.settling
        && eval.planned.read_on != eval.prior.read_on
        && ((eval.answer.pings.is_empty() && eval.target.expected == Expected::Absent)
            || eval.seen > eval.page
            || eval.evicted_pings)
    {
        // Bound empty polls without counting a take or replacing the last take's record.
        let batch = eval
            .watched
            .spend(eval.target.put(call.cx.place, eval.mark, &eval.planned)?);
        Ok(done(&eval.answer, batch))
    } else {
        Ok(done(&eval.answer, Batch::new()))
    }
}
