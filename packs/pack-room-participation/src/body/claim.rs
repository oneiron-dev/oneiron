//! The claim line (the design's part 4.2): `room.claim` and `room.release`. A row takes the line of a turn at a
//! generation, or frees it; no row is ever changed. Each row is written FROM the turn it is about: the turn's
//! readers read it and the turn's erase takes it.

use super::{RoomBody, acts_for, encode, id_of_key, over_bound, unreadable, within_ceiling, write_context};
use crate::claim_line::{ClaimMove, Line, LineRow, ReleaseMove, addressed_admits, claim_move, read_line, release_move, slot_scope};
use crate::forms::{ClaimArgs, ClaimStored, Claimed, OnceFor, OnceScope, ReleaseArgs, Released, TasksListArgs, Turn};
use crate::posture::PostureMode;
use crate::{keys, kinds, leans_on, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};
use std::collections::BTreeSet;

/// The start of the key of every row of one turn's line: the turn's stored id, then `/claim/`.
pub(crate) fn line_prefix(turn: &Id) -> Vec<u8> {
    [turn.to_stored().as_slice(), b"/claim/"].concat()
}

/// The key of one row of the line: the agent's id and the generation as hex, then `h` (holds) or `f` (frees).
pub(crate) fn claim_key(turn: &Id, agent: &Id, generation: u64, frees: bool) -> RowKey {
    let part = format!("{}/{generation:016x}/{}", agent.to_hex(), if frees { 'f' } else { 'h' });
    RowKey::new(kinds::CLAIM, [line_prefix(turn), part.into_bytes()].concat())
}

/// The rows of one turn's line as the act's view gives them, cut to `place` where one is handed in (a call by a
/// person or another pack is cut to the call's place; a row out of reach is not there).
pub(crate) fn line_rows(view: &dyn View, place: Option<&Place>, turn: &Id) -> Result<Vec<ClaimStored>, Refusal> {
    let rows = view.scan(&kinds::CLAIM, &line_prefix(turn));
    within_ceiling(rows.len(), "the line of that turn holds more rows than one read takes (4096)")?;
    Ok(rows
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::CLAIM && place.is_none_or(|place| row.place.is_inside(place)))
        .filter_map(|(_, row)| row.read_in_form::<ClaimStored>().ok())
        .collect())
}

/// The line the stored rows settle to.
pub(crate) fn line_of(rows: &[ClaimStored]) -> Result<Line<Id>, Refusal> {
    let rows: Vec<LineRow<Id>> = rows.iter().map(as_line_row).collect();
    // NEED[G50]: who answered the slot is read from `talk`'s turns that carry `once_for` of this turn; until its
    // real turns exist no answer seals a claim.
    read_line(&rows, &BTreeSet::new()).map_err(|_| over_bound("the line of that turn holds more claims than one settling takes"))
}

fn as_line_row(stored: &ClaimStored) -> LineRow<Id> {
    LineRow { agent: stored.agent, generation: stored.generation, frees: stored.frees }
}

/// The turn a claim is taken on, where its row is one of `talk.turn`. A row that is no turn of `talk` names nobody,
/// so its one slot is the turn's (one answer of anybody).
fn turn_of(turn_row: &Row) -> Option<Turn> {
    (turn_row.kind == leans_on::TALK_TURN).then(|| turn_row.read_in_form::<Turn>().ok()).flatten()
}

/// Whether the actor holds an open task made from the turn's thread, as `tasks.list` answers the actor's own call
/// (the tasks it is shown at the act's place). Anything but a done answer with a task in it is "none": a refused
/// or held read admits nobody.
fn holds_open_task(core: &dyn CoreCalls, turn: &Turn, agent: Id) -> bool {
    // NAMES[tasks]: `ListArgs` spelt again; `TasksSeen` begins with its list of tasks, whose length is all that is read.
    let asked = TasksListArgs { asked: Some(agent), origin: Some(turn.thread.unwrap_or(turn.room)), role: None, live_only: true, count: 1, after: None };
    match core.call_verb(&leans_on::TASKS_LIST, &ActInput { args: encode(&asked), ..ActInput::default() }.encode()) {
        InnerCall::Done(seen) => postcard::take_from_bytes::<u32>(&seen).is_ok_and(|(tasks, _)| tasks > 0),
        _ => false,
    }
}

fn not_addressed() -> Refusal {
    Refusal::new(words::NOT_ADDRESSED, "the turn names others: this agent is not named and holds no open task of its thread")
}

fn not_in_thread() -> Refusal {
    Refusal::new(words::NOT_IN_THREAD, "no turn is shown at that key at this place: the agent is not part of its thread")
}

/// `room.claim`.
pub(crate) fn claim(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ClaimArgs) -> Result<Answer, Refusal> {
    let agent = acts_for(cx, args.agent)?;
    let turn_row = view.get(&args.turn).filter(|row| row.place.is_inside(&cx.place)).ok_or_else(not_in_thread)?;
    let turn = id_of_key(&args.turn).ok_or_else(|| unreadable("the key of the turn begins with no id"))?;
    let stands = turn_of(&turn_row);
    let addressed = stands.as_ref().map_or(&[][..], |turn| turn.addressed_to.as_slice());
    if !addressed_admits(addressed, &agent, || stands.as_ref().is_some_and(|turn| holds_open_task(core, turn, agent))) {
        return Err(not_addressed());
    }
    if body.posture(cx, core, agent).mode == PostureMode::Silent {
        return Err(Refusal::new(words::POSTURE_HOLDS, format!("the agent's posture there is silent: the key {} lets it speak", keys::POSTURE)));
    }
    let rows = line_rows(view, Some(&cx.place), &turn)?;
    let claimed = |scope: OnceScope, generation: u64| Claimed { once_for: OnceFor { turn, scope }, generation };
    // NEED[ROSTER], NEED[G89]: a holder that lost its place on the roster or in the audience, or whose try ended,
    // has released the line (`speech_grounds::claim_holder_released`); until the roster's read and the close hook
    // of a try are there, only a row that frees the line frees it.
    let holder_released = false;
    match claim_move(&line_of(&rows)?, &agent, holder_released) {
        ClaimMove::Take { generation } => {
            let scope = slot_scope(addressed, &agent);
            let key = claim_key(&turn, &agent, generation, false);
            let stored = ClaimStored { turn, agent, generation, frees: false, at: cx.at, scope };
            let draft = Draft::in_form(key.clone(), kinds::CLAIM, cx.place, &stored).map_err(|_| unreadable("the claim does not encode"))?;
            // Expecting the row absent: of two claims of one agent and generation one commits (GA-6).
            let batch = core.memory().put_table_row(view, body.kind(&kinds::CLAIM), &write_context(cx), draft, std::slice::from_ref(&args.turn))?.expect(key, Expected::Absent);
            Ok(Answer { output: encode(&claimed(scope, generation)), batch, ends_in: Some(receipts::CLAIMED), ..Answer::default() })
        }
        ClaimMove::HoldsAlready { generation } => {
            let scope = rows.iter().find(|row| !row.frees && row.agent == agent && row.generation == generation).map_or(OnceScope::All, |row| row.scope);
            Ok(Answer { output: encode(&claimed(scope, generation)), ends_in: Some(receipts::CLAIMED), ..Answer::default() })
        }
        // The holder is named only while this act's view shows its row: an erased agent is named by no answer.
        ClaimMove::HeldBy { holder, generation } if super::shown(view, holder) => Err(Refusal::new(words::LINE_HELD, format!("the line of that turn is held, at generation {generation}, by {}", holder.to_hex()))),
        ClaimMove::HeldBy { generation, .. } => Err(Refusal::new(words::LINE_HELD, format!("the line of that turn is held, at generation {generation}, by an agent this act is not shown"))),
    }
}

/// `room.release`: silence is a valid end. It frees the line and leaves the slot open.
pub(crate) fn release(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ReleaseArgs) -> Result<Answer, Refusal> {
    let agent = acts_for(cx, args.agent)?;
    let turn = id_of_key(&args.turn).ok_or_else(|| unreadable("the key of the turn begins with no id"))?;
    let stored_rows = line_rows(view, Some(&cx.place), &turn)?;
    let rows: Vec<LineRow<Id>> = stored_rows.iter().map(as_line_row).collect();
    let released = Answer { output: encode(&Released { turn, generation: args.generation }), ends_in: Some(receipts::RELEASED), ..Answer::default() };
    match release_move(&rows, &agent, args.generation) {
        ReleaseMove::NotTaken => Err(Refusal::new(words::SLOT_SCOPE, "the agent took no claim of that generation on that turn")),
        ReleaseMove::FreeAlready => Ok(released),
        ReleaseMove::Free => {
            let key = claim_key(&turn, &agent, args.generation, true);
            let scope = stored_rows.iter().find(|row| !row.frees && row.agent == agent && row.generation == args.generation).map_or(OnceScope::All, |row| row.scope);
            let stored = ClaimStored { turn, agent, generation: args.generation, frees: true, at: cx.at, scope };
            let draft = Draft::in_form(key.clone(), kinds::CLAIM, cx.place, &stored).map_err(|_| unreadable("the release does not encode"))?;
            let batch = core.memory().put_table_row(view, body.kind(&kinds::CLAIM), &write_context(cx), draft, std::slice::from_ref(&args.turn))?.expect(key, Expected::Absent);
            Ok(Answer { batch, ..released })
        }
    }
}
