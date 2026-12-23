//! The entry that hears each new turn (the design's part 4.1) and the hook before `talk`'s two post verbs (part 3.4).
//! The entry reads each new turn's stamped fields, never its text (ROOM-I1), works out whom the stretch wakes and
//! asks `dispatch.wake` for each; it writes no row. The hook only refuses more: it gives nothing.

use super::claim::{line_of, line_rows};
use super::turn::{StampedTurn, stamped_turn};
use super::{RoomBody, encode, over_bound};
use crate::claim_line::{PostOnALine, PostRead, SkipFor, guard_agent_post};
use crate::forms::{Cause, TurnPlacing, WakeArgs, Wakes};
use crate::wake_plan::{HeardTurn, RoomValues, wakes_of_a_stretch};
use crate::{keys, leans_on, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::conversation::TABLE_TURN;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeardChanges, HeardHow, HookOutcome, HookPoint, InnerCall};
use std::collections::BTreeMap;

/// What the roster's read says of one heard turn's room and thread, as plain values.
// NEED[ROSTER]: the ONE place the roster's run changes. `scope.read_roster` gives, for the turn's room and thread:
// the agents on the roster with their typed handles (who of `addressed_to` is an agent, whether the writer is a
// human), a private thread's members (who is wakeable), and who is present (the host's walk,
// `host_walk::room_host`, with `project.read_seats` and `project.read_parent_chain` for the rings; each agent's
// posture there by `RoomBody::posture`; the value of `room.unnamed_wake`). Until that read exists the entry knows
// nobody of the room and wakes nobody: no roster is copied and none is guessed.
fn room_values(_cx: &ActContext, _view: &dyn View, _core: &dyn CoreCalls, _row: &Row, _turn: &StampedTurn) -> Option<RoomValues<Id>> {
    None
}

/// `room.heard`: one stretch of committed changes of turns. Answering acknowledges the stretch, so a row that is no
/// turn as `talk` posts one is passed over and stops nothing.
// NEED[ROOM-N3]: no turn `talk` writes is in a stretch yet. The kind this pack hears (`leans_on::TALK_TURN`) is not the
// kind of such a turn, and the core shows a turn of a room or a private thread to its roster and the Owner alone. The
// row a-turn-in-a-room-wakes-the-agent-it-names mends both.
pub(crate) fn heard(_body: &RoomBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, input: &[u8]) -> Result<Answer, Refusal> {
    let heard = HeardChanges::read(input)?;
    let mut stretch = Vec::new();
    // Every turn read, and where its row stands.
    let mut stands_at: BTreeMap<Id, (RowKey, Place)> = BTreeMap::new();
    for change in &heard.changes {
        // A turn is written once: only a new row wakes. An archive or an erase of a turn wakes nobody, and this
        // pack keeps no row of its own about a turn that it would have to drop here (a claim goes with its turn).
        if change.how != HeardHow::Written {
            continue;
        }
        let Some(row) = view.get(&change.key) else { continue };
        let Some(turn) = stamped_turn(&change.key, &row) else { continue };
        stands_at.insert(turn.id, (change.key.clone(), row.place));
        let Some(room) = room_values(cx, view, core, &row, &turn) else { continue };
        let stands_in = (turn.room, turn.thread);
        stretch.push(HeardTurn { turn: turn.id, stands_in, speaker: turn.author, room });
    }
    let wakes = wakes_of_a_stretch(&stretch).map_err(|_| over_bound("a turn names more people than one reading takes (4096)"))?;
    let mut asked = 0;
    for wake in &wakes {
        let (key, place) = &stands_at[&wake.turn];
        // The wake is asked at the place of its cause row; its id is the fingerprint of the agent and the cause, so
        // a turn heard twice gives no second wake.
        let cause = Cause {
            kind: TABLE_TURN,
            row: key.clone(),
        };
        let args = WakeArgs {
            agent: wake.agent,
            cause,
            line: None,
            class: None,
            job: None,
            from: None,
        };
        match core.call_verb(&leans_on::DISPATCH_WAKE, &ActInput { place: Some(*place), args: encode(&args), ..ActInput::default() }.encode()) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => asked += 1,
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            // One wake that is refused (the agent is off, its seat is gone) does not stop the stretch.
            InnerCall::Refused(_) => {}
        }
    }
    let word = if asked > 0 { receipts::WOKEN } else { receipts::OPEN_GROUND };
    let told = Wakes { turns: stands_at.len() as u32, wakes: asked };
    Ok(Answer { output: encode(&told), ends_in: Some(word), ..Answer::default() })
}

/// The hook `room.guard_speech`, before `talk.turn.post` and `talk.stream.begin`, for agents (the Gate runs it for
/// no human's post): a post goes on only from the holder of the line of the turn it answers, with `once_for` in
/// the scope of its claim. It fails CLOSED: with `room.claim_before_speaking` on, a post that carries no
/// `once_for`, whose arguments do not decode, or whose line is over its ceiling is skipped, never let through.
pub(crate) fn guard_speech(body: &RoomBody, cx: &ActContext, view: &dyn View, point: &HookPoint) -> HookOutcome {
    // NEED[G34]: the proved actor of the post is the agent. An act whose actor is no person names no agent to guard
    // (a seat's act under another pack's holder); the Gate hands this hook an agent's own act only.
    if cx.actor.kind != HolderKind::Person {
        return HookOutcome::Continue;
    }
    let agent = cx.actor.id;
    let claim_before_speaking = body.setting(cx, &keys::CLAIM_BEFORE_SPEAKING).as_bool().unwrap_or(true);
    let args = postcard::from_bytes::<ActInput>(&point.args).map(|frame| frame.args).unwrap_or_else(|_| point.args.clone());
    // NEED[ROSTER]: "the agent may not speak there" (ROOM-I2: it is named, holds a task, or may chime and is the
    // host or takes part; `speech_grounds::ground_to_speak`) is judged from the roster's read and skips with
    // `room.not_in_thread`; until it is there this hook guards the line and the slot's scope only.
    let rows;
    // Both verbs' arguments begin with the whole placing.
    let read = match postcard::take_from_bytes::<TurnPlacing>(&args).map(|(placing, _)| placing.once_for) {
        Err(_) => PostRead::Unreadable,
        Ok(None) => PostRead::NoOnceFor,
        Ok(Some(once_for)) => match line_rows(view, None, &once_for.turn).and_then(|read| line_of(&read).map(|line| (read, line))) {
            Err(_) => PostRead::LineOverCeiling,
            Ok((read, line)) => {
                rows = read;
                // The agent's live claim (no row frees its generation; the highest where two machines left two): one
                // pass for the generations it freed, one for its claims, never a pass inside a pass.
                let freed: std::collections::BTreeSet<u64> = rows.iter().filter(|row| row.frees && row.agent == agent).map(|row| row.generation).collect();
                let claimed_scope = rows.iter().filter(|row| !row.frees && row.agent == agent && !freed.contains(&row.generation)).max_by_key(|row| row.generation).map(|row| row.scope);
                PostRead::OnALine(line, PostOnALine { agent: &agent, scope: once_for.scope, claimed_scope, claim_before_speaking })
            }
        },
    };
    let lets_through = format!("the key {} lets a post through", keys::CLAIM_BEFORE_SPEAKING);
    let reason = match guard_agent_post(&read, claim_before_speaking) {
        None => return HookOutcome::Continue,
        Some(SkipFor::SlotScope) => format!("{}: the post's once_for is not in the scope of the slot its claim answered with", words::SLOT_SCOPE),
        Some(SkipFor::NoOnceFor) => format!("{}: the post lacks once_for in the scope of its slot; call room.claim and post with the once_for it answers ({lets_through})", words::SLOT_SCOPE),
        Some(SkipFor::Unreadable) => format!("{}: the post's arguments do not read as the head of a post ({lets_through})", words::INPUT_UNREADABLE),
        Some(SkipFor::LineOverCeiling) => format!("{}: the line of the turn it answers holds more rows than one read takes (4096) ({lets_through})", words::OVER_BOUND),
        Some(SkipFor::LineHeld(None)) => format!("{}: the agent does not hold the line of the turn it answers; call room.claim first ({lets_through})", words::LINE_HELD),
        Some(SkipFor::LineHeld(Some(holder))) if super::shown(view, holder) => format!("{}: the line of the turn it answers is held by {}", words::LINE_HELD, holder.to_hex()),
        Some(SkipFor::LineHeld(Some(_))) => format!("{}: the line of the turn it answers is held by an agent this act is not shown", words::LINE_HELD),
    };
    HookOutcome::Skip { reason }
}
