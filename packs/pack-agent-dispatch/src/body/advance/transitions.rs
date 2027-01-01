//! Inputs for the existing direct transition tests, independent of the durable forms.
use super::*;
use core_pack_api::rows::scope::{Moment, Place};

pub(crate) struct PrepareParams {
    pub run: Id,
    pub agent: Id,
    pub place: Place,
    pub wake: Id,
    pub cause: Cause,
    pub task: Id,
    pub attempt: Id,
    pub expected: u64,
    pub owner_act: Id,
    pub seat: Option<Name>,
}

pub(crate) fn prepare_cursor(
    existing: Option<&Cursor>,
    p: &PrepareParams,
    now: Moment,
) -> Result<Cursor, Refusal> {
    let run = Run {
        id: p.run,
        agent: p.agent,
        place: p.place,
        wake: p.wake,
        cause: p.cause.clone(),
        origin: Origin::Task {
            task: p.task,
            attempt: p.attempt,
        },
    };
    Ok(run
        .slot(existing, &[], p.expected, now)?
        .reserve(run, &[], p.owner_act, p.seat.clone()))
}

pub(crate) struct PrepareRoomParams {
    pub run: Id,
    pub agent: Id,
    pub place: Place,
    pub wake: Id,
    pub cause: Cause,
    pub room: Id,
    pub turn: Id,
    pub sources: Vec<RowKey>,
    pub expected: u64,
    pub owner_act: Id,
    pub seat: Option<Name>,
}

pub(crate) fn prepare_room_cursor(
    existing: Option<&Cursor>,
    p: &PrepareRoomParams,
    now: Moment,
) -> Result<Cursor, Refusal> {
    let run = Run {
        id: p.run,
        agent: p.agent,
        place: p.place,
        wake: p.wake,
        cause: p.cause.clone(),
        origin: Origin::Room {
            room: p.room,
            turn: p.turn,
        },
    };
    Ok(run.slot(existing, &p.sources, p.expected, now)?.reserve(
        run,
        &p.sources,
        p.owner_act,
        p.seat.clone(),
    ))
}

pub(crate) fn settle_cursor_ended(
    cur: &Cursor,
    generation: u64,
    act: Id,
    end: SeatEnd,
    now: Moment,
) -> Result<Cursor, Refusal> {
    let mut cursor = cur.clone();
    let ended = SeatEnded {
        end,
        undone: vec![],
        streams: vec![],
    };
    cursor.settle(generation, act, Settlement::Ended(&ended), now)?;
    Ok(cursor)
}
pub(crate) fn settle_cursor_failed(
    cur: &Cursor,
    generation: u64,
    act: Id,
    word: Name,
) -> Result<Cursor, Refusal> {
    let mut cursor = cur.clone();
    cursor.settle(generation, act, Settlement::Failed(&word), Moment(0))?;
    Ok(cursor)
}
pub(crate) fn settle_cursor_unknown(
    cur: &Cursor,
    generation: u64,
    act: Id,
) -> Result<Cursor, Refusal> {
    let mut cursor = cur.clone();
    cursor.settle(generation, act, Settlement::Unknown, Moment(0))?;
    Ok(cursor)
}
pub(crate) use settle_cursor_ended as settle_room_cursor_ended;
pub(crate) use settle_cursor_failed as settle_room_cursor_failed;
pub(crate) use settle_cursor_unknown as settle_room_cursor_unknown;
