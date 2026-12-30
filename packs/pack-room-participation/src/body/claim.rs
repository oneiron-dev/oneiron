//! The claim line (the design's part 4.2): `room.claim` and `room.release`. A row takes the line of a turn at a
//! generation, or frees it; NO ROW IS EVER CHANGED (the generation is in its key), so a turn's line grows by one
//! row for each claim and release, and rows written on two machines meet as a set with nothing written at the
//! meeting. Each row is written FROM the turn it is about: the turn's readers read it and the turn's erase takes it.

use super::roster;
use super::turn::{RoomTurns, StampedTurn, stamped_turn};
use crate::speech_grounds::{AnsweredTurn, HolderNow, claim_holder_released};
use super::{RoomBody, acts_for, encode, id_of_key, over_bound, unreadable, within_ceiling, write_context};
use crate::claim_line::{ClaimMove, Line, LineRow, ReleaseMove, addressed_admits, claim_move, holds_a_task_on_some_page, read_line, release_move, slot_scope};
use crate::forms::{
    ClaimArgs, ClaimStored, Claimed, OnceFor, OnceScope, ReleaseArgs, Released, TASK_PAGES_CEILING,
    TASKS_ROLE_TASK, TasksListArgs, task_page,
};
use crate::posture::PostureMode;
use crate::{keys, kinds, leans_on, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::WriterClass;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};
use std::collections::BTreeSet;

/// The start of the key of every row of one turn's line: the turn's stored id, then `/claim/`.
pub(crate) fn line_prefix(turn: &Id) -> Vec<u8> {
    [turn.to_stored().as_slice(), b"/claim/"].concat()
}

/// The key of one row of the line, as published: after the line's prefix the agent's stored id, the generation in
/// 8 big-endian bytes, then `/h` (holds) or `/f` (frees). Of two rows the lower agent, then the lower generation,
/// is the lower key.
pub(crate) fn claim_key(turn: &Id, agent: &Id, generation: u64, frees: bool) -> RowKey {
    let mark: &[u8] = if frees { b"/f" } else { b"/h" };
    RowKey::new(kinds::CLAIM, [line_prefix(turn).as_slice(), agent.to_stored().as_slice(), &generation.to_be_bytes(), mark].concat())
}

/// One NEW row of the line, written from the turn at the act's place and expecting NO row at its key: a row is
/// never written again, so a claim never reads its own row (the move was judged on the line cut to the act's
/// place, and a row that stands at this key out of that cut refuses the write, never yields to it); of two writes
/// of one agent and generation one commits (GA-6).
fn put_claim(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, turn: &RowKey, stored: &ClaimStored) -> Result<Batch, Refusal> {
    let key = claim_key(&stored.turn, &stored.agent, stored.generation, stored.frees);
    let draft = Draft::in_form(key.clone(), kinds::CLAIM, cx.place, stored).map_err(|_| unreadable("the claim does not encode"))?;
    Ok(core.memory().put_table_row(view, body.kind(&kinds::CLAIM), &write_context(cx), draft, std::slice::from_ref(turn))?.expect(key, Expected::Absent))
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
pub(super) fn line_of(
    rows: &[ClaimStored],
    answered_by: &BTreeSet<Id>,
) -> Result<Line<Id>, Refusal> {
    let rows: Vec<LineRow<Id>> = rows.iter().map(as_line_row).collect();
    read_line(&rows, answered_by)
        .map_err(|_| over_bound("the line of that turn holds more claims than one settling takes"))
}

/// An answer seals its holder's claim even if the holder has since left. For an
/// unsealed line ask Scope at the turn, never at a room named only by the claimant.
/// A caller's nested roster read inherits the act's place, so a broader act cannot
/// establish that a holder left the audience of a private turn.
fn released(core: &dyn CoreCalls, place: &Place, holder: Id, turn: &StampedTurn) -> bool {
    let Some(roster) = roster::read(core, turn.room) else {
        return false;
    };
    let Some(member) = roster.member(&holder) else {
        return false;
    };
    let class = |id| roster::class(&roster, id);
    let now = HolderNow {
        class: class(holder),
        in_private_audience: roster.private_thread.then_some(member.in_now),
        stands_there: member.in_now,
        speaks_as_persona: member.in_now && member.agent,
    };
    let mut answered = AnsweredTurn {
        in_this_room: true,
        speaker: class(turn.author),
        named: turn
            .addressed_to
            .iter()
            .map(|&id| (id, class(id)))
            .collect(),
        task_holders: BTreeSet::new(),
        claim_holder: Some(holder),
    };
    if member.in_now && member.agent && !turn.addressed_to.contains(&holder) {
        let origins = BTreeSet::from([turn.thread.unwrap_or(turn.id)]);
        let Some(holders) = roster::task_holders(core, &origins) else {
            return false;
        };
        answered.task_holders = holders;
    }
    let leader = roster::leader(core, place, &roster);
    claim_holder_released(&holder, now, &answered, leader.as_ref())
}

fn as_line_row(stored: &ClaimStored) -> LineRow<Id> {
    LineRow { agent: stored.agent, generation: stored.generation, frees: stored.frees }
}

/// Whether the agent HOLDS an open task made from `origin` (the turn's thread; the turn itself where it opens
/// one), as `tasks.list` answers the actor's own call (the tasks it is shown at the act's place): a task assigned
/// to it, never an open ask that names it (the old door's holder was the assignee alone, old
/// `crates/oneiron/src/workspace_roster/participation.rs`). `tasks` walks a bounded stretch of the place's tasks
/// in one call and filters after: EVERY page is asked, from `next` to `next`, until one holds a task or none is
/// left, so a rightful holder is never refused because other tasks sort first. Anything but a done answer that
/// reads is "none": a refused or held read admits nobody. `tasks.list` acts at the call's place, the place this
/// claim was judged at (its frame names none), and the Gate lets the read through only where BOTH the actor's
/// Grant and this pack's own give `tasks.list` (the declaration asks for it). `None`: more pages came than the
/// walk's ceiling takes.
fn holds_open_task(core: &dyn CoreCalls, origin: Id, agent: Id) -> Option<bool> {
    holds_a_task_on_some_page(TASK_PAGES_CEILING, |after| {
        // NAMES[tasks]: `ListArgs` spelt again; of `TasksSeen` the length of its list and, where it is empty, `next`.
        let asked = TasksListArgs { asked: Some(agent), origin: Some(origin), role: Some(TASKS_ROLE_TASK), live_only: true, count: 1, after: after.copied() };
        match core.call_verb(&leans_on::TASKS_LIST, &ActInput { args: encode(&asked), ..ActInput::default() }.encode()) {
            InnerCall::Done(seen) => task_page(&seen),
            _ => None,
        }
    })
}

/// A line over its ceiling refuses a claim and a release with the word of the bound AND the Setting that lets an
/// agent's post through without a claim: the refusal names its key.
pub(crate) fn naming_the_key(refusal: Refusal) -> Refusal {
    Refusal::new(refusal.word, format!("{}; the key {} lets a post through without a claim", refusal.why, keys::CLAIM_BEFORE_SPEAKING))
}

fn not_addressed() -> Refusal {
    Refusal::new(words::NOT_ADDRESSED, "the turn does not name this agent, and it holds no open task of the turn's thread: an agent claims no turn that names others, and none that names nobody")
}

fn not_in_thread() -> Refusal {
    Refusal::new(words::NOT_IN_THREAD, "no turn is shown at that key at this place: the agent is not part of its thread")
}

/// `room.claim`.
pub(crate) fn claim(body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ClaimArgs) -> Result<Answer, Refusal> {
    let agent = acts_for(cx, args.agent)?;
    let turn_row = view.get(&args.turn).filter(|row| row.place.is_inside(&cx.place)).ok_or_else(not_in_thread)?;
    let turn = id_of_key(&args.turn)
        .ok_or_else(|| unreadable("the key of the turn ends in no id"))?;
    // A row that is no turn of `talk` names nobody, so its one slot is the turn's (one answer of anybody).
    let stands = stamped_turn(&args.turn, &turn_row);
    let addressed = stands.as_ref().map_or(&[][..], |turn| turn.addressed_to.as_slice());
    // The class of the act's proved actor, as the Gate read it from the vault's own row of that person: a caller
    // whose class is not proved is no person. A task's origin is the thread the turn stands in, or the turn itself;
    // the task is asked for an agent only (`addressed_admits`).
    let is_a_person = core.memory().writer().is_some_and(|writer| writer.class == WriterClass::Human);
    let origin = stands.as_ref().and_then(|turn| turn.thread).unwrap_or(turn);
    let mut pages_over_ceiling = false;
    let task_ground = || holds_open_task(core, origin, agent).unwrap_or_else(|| {
        pages_over_ceiling = true;
        false
    });
    if !addressed_admits(addressed, &agent, is_a_person, task_ground) {
        // Past the ceiling of the walk the answer is the bound's word with its ceiling, never "not addressed".
        return Err(if pages_over_ceiling { over_bound("the tasks at that place fill more pages of tasks.list than one claim asks (4096 pages)") } else { not_addressed() });
    }
    if body.posture(cx, core, agent).mode == PostureMode::Silent {
        return Err(Refusal::new(words::POSTURE_HOLDS, format!("the agent's posture there is silent: the key {} lets it speak", keys::POSTURE)));
    }
    let rows = line_rows(view, Some(&cx.place), &turn).map_err(naming_the_key)?;
    let claimed = |scope: OnceScope, generation: u64| Claimed { once_for: OnceFor { turn, scope }, generation };
    let answered_by = stands
        .as_ref()
        .filter(|_| !rows.is_empty())
        .and_then(|post| {
            RoomTurns::read(view, &cx.place, post.room, None)
                .answerers
                .remove(&turn)
        })
        .unwrap_or_default();
    let line = line_of(&rows, &answered_by).map_err(naming_the_key)?;
    let holder_released = match (&line, &stands) {
        (Line::Held { holder, .. }, Some(post))
            if *holder != agent && !answered_by.contains(holder) && turn_row.place == cx.place =>
        {
            released(core, &turn_row.place, *holder, post)
        }
        _ => false,
    };
    match claim_move(&line, &agent, holder_released) {
        ClaimMove::Take { generation } => {
            let scope = slot_scope(addressed, &agent);
            let batch = put_claim(body, cx, view, core, &args.turn, &ClaimStored { turn, agent, generation, frees: false, at: cx.at, scope })?;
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
    let turn = id_of_key(&args.turn)
        .ok_or_else(|| unreadable("the key of the turn ends in no id"))?;
    let stored_rows = line_rows(view, Some(&cx.place), &turn).map_err(naming_the_key)?;
    let rows: Vec<LineRow<Id>> = stored_rows.iter().map(as_line_row).collect();
    let released = Answer { output: encode(&Released { turn, generation: args.generation }), ends_in: Some(receipts::RELEASED), ..Answer::default() };
    match release_move(&rows, &agent, args.generation) {
        ReleaseMove::NotTaken => Err(Refusal::new(words::SLOT_SCOPE, "the agent took no claim of that generation on that turn")),
        ReleaseMove::FreeAlready => Ok(released),
        ReleaseMove::Free => {
            let scope = stored_rows.iter().find(|row| !row.frees && row.agent == agent && row.generation == args.generation).map_or(OnceScope::All, |row| row.scope);
            let batch = put_claim(body, cx, view, core, &args.turn, &ClaimStored { turn, agent, generation: args.generation, frees: true, at: cx.at, scope })?;
            Ok(Answer { batch, ..released })
        }
    }
}
