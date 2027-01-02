//! The entry that hears each new turn (the design's part 4.1) and the hook before `talk`'s two post verbs (part 3.4).
//! The entry reads each new turn's stamped fields, never its text (ROOM-I1), works out whom the stretch wakes and
//! asks `dispatch.wake` for each; it writes no row. The hook only refuses more: it gives nothing.

use super::claim::{line_of, line_rows};
use super::turn::{
    PostedTurn, RoomTurns, StampedTurn, any_turn, message_target, post_target, posted_turn, turn_for_post,
};
use super::{RoomBody, encode, offer, over_bound, roster, task};
use crate::claim_line::{Line, PostOnALine, PostRead, SkipFor, guard_agent_post};
use crate::facet_wake::facets_by_agent;
use crate::forms::{CardRef, Cause, TurnPlacing, WakeArgs, Wakes};
use crate::posture::PostureMode;
use crate::speech_grounds::{self, ActorClass, AnsweredTurn, SpeechFacts};
use crate::wake_plan::{HeardTurn, RoomValues, wakes_of_a_stretch};
use crate::wake_rule::{UnnamedWake, WakeCause};
use crate::{keys, leans_on, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::conversation::{TABLE_TURN, TurnId};
use core_pack_api::rows::scope::Window;
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CoreCalls, HeardChanges, HeardHow, HeldAct, HookOutcome,
    HookPoint, InnerCall, READ_ROSTER, ScopeRoster, ScopeRosterQuery,
};
use forms_talk::{ReadThreadsArgs, ThreadsRead, TurnFacetsArgs, TurnFacetsOut};
use std::collections::{BTreeMap, BTreeSet};

/// What another pack answers about a turn. `Absent`: nothing is at hand, and the turn wakes nobody.
enum Asked<T> {
    Values(T),
    Absent,
    Held(HeldAct),
}

/// The facets a turn names: a turn names only people, and `talk` keeps beside it which facets of them were meant. A
/// refusal stops the stretch, which is then heard again: woken as no facet, an agent would answer as somebody else.
fn named_facets(
    core: &dyn CoreCalls,
    row: &Row,
    turn: &StampedTurn,
) -> Result<Asked<BTreeMap<Id, BTreeSet<String>>>, Refusal> {
    let args = TurnFacetsArgs {
        room: turn.room,
        turns: vec![turn.id],
    };
    let input = ActInput {
        place: Some(row.place),
        args: encode(&args),
        ..ActInput::default()
    };
    let bytes = match core.call_verb(&leans_on::TALK_READ_TURN_FACETS, &input.encode()) {
        InnerCall::Done(bytes) => bytes,
        InnerCall::DoneNotAtHand(_) => return Ok(Asked::Absent),
        InnerCall::Held(held) => return Ok(Asked::Held(held)),
        // Another pack keeps the turns here, and its turns name people alone.
        InnerCall::Refused(refusal) if refusal.word == leans_on::NO_SUCH_VERB => {
            return Ok(Asked::Values(BTreeMap::new()));
        }
        InnerCall::Refused(refusal) => return Err(refusal),
    };
    let read: TurnFacetsOut = postcard::from_bytes(&bytes)
        .map_err(|_| super::unreadable("the facets of a turn do not decode as TurnFacetsOut"))?;
    let of_the_turn = read
        .rows
        .into_iter()
        .filter(|facets| facets.turn == turn.id);
    let mentions: Vec<_> = of_the_turn
        .flat_map(|facets| facets.addressed_facets)
        .collect();
    Ok(Asked::Values(facets_by_agent(&mentions)))
}

/// The hearing can see the answered turn without being shown its message rows. Ask Talk's
/// text-free index where the message stands. A thread identifies a turn only when its
/// root is the sole visible turn; never assume a reply's author is the root's author.
fn message_root(core: &dyn CoreCalls, row: &Row, room: Id, message: Id) -> Option<Id> {
    let args = ReadThreadsArgs {
        room,
        of: vec![message],
        after: None,
        rows: 0,
    };
    let input = ActInput {
        place: Some(row.place),
        args: encode(&args),
        ..ActInput::default()
    };
    let InnerCall::Done(bytes) = core.call_verb(&leans_on::TALK_READ_THREADS, &input.encode()) else {
        return None;
    };
    let read: ThreadsRead = postcard::from_bytes(&bytes).ok()?;
    let (_, thread) = read.of.into_iter().find(|(id, _)| *id == message)?;
    let links = read.threads.iter().find(|t| t.thread == thread)?;
    (links.root_at.is_some() && links.last_reply_at.is_none()).then_some(thread.root)
}

/// Follow only an explicit answer, never a bare head or thread.
fn answered_author(
    view: &dyn View,
    core: &dyn CoreCalls,
    row: &Row,
    post: &PostedTurn,
) -> Option<Id> {
    let turn = &post.turn;
    let answered_id = post.answers.or(post.once_for)?;
    let lookup = |id| turn_for_post(view, &row.place, turn.room, turn.thread, id);
    if let Some(answered) = lookup(answered_id) {
        return Some(answered.author);
    }
    let message = post.answers?;
    if let Some(root) = message_root(core, row, turn.room, message) {
        return lookup(root).map(|answered| answered.author);
    }
    let head = row.field_in_form::<Option<TurnId>>("follows").ok().flatten();
    let target = message_target(view, &row.place, turn.room, turn.thread, head.map(|id| id.0), message);
    lookup(target).map(|answered| answered.author)
}

fn open_holders(
    cx: &ActContext,
    core: &dyn CoreCalls,
    row: &Row,
    post: &PostedTurn,
) -> BTreeSet<Id> {
    let turn = &post.turn;
    let mut origins = BTreeSet::from([turn.id]);
    origins.extend(turn.thread);
    origins.extend(post.answers);
    origins.extend(post.once_for);
    let mut holders = roster::task_holders(core, &origins).unwrap_or_default();
    // The hearing job runs at the vault. tasks.by_origin only walks the call's place
    // unless we also name the room. A later assignment must not wake an earlier turn.
    if !row.place.is_inside(&cx.place)
        && let Some(assigned) = roster::assignments(core, &origins, vec![row.place])
    {
        holders.extend(assigned.filter(|(_, since)| *since <= post.at).map(|(agent, _)| agent));
    }
    holders
}

fn watchers(
    body: &RoomBody,
    cx: &ActContext,
    core: &dyn CoreCalls,
    row: &Row,
    wakeable: &BTreeSet<Id>,
) -> BTreeSet<Id> {
    let place_watch = core
        .setting_at(&keys::WATCH_UNNAMED, &row.place)
        .ok()
        .and_then(|v| v.as_bool())
        == Some(true);
    let mode = core.setting_at(&keys::POSTURE, &row.place).ok();
    let mode = mode.as_ref().unwrap_or_else(|| body.setting(cx, &keys::POSTURE));
    let place = RoomBody::read_posture(mode, &Value::Absent);
    let mut watchers = BTreeSet::new();
    for &agent in wakeable {
        let person_watch = core
            .setting_of_person(&keys::WATCH_UNNAMED, agent)
            .ok()
            .and_then(|v| v.as_bool());
        if person_watch.unwrap_or(place_watch) {
            let own = core.setting_of_person(&keys::POSTURE, agent).unwrap_or(Value::Absent);
            let posture = place.stricter(RoomBody::read_posture(&own, &Value::Absent));
            if posture.mode != PostureMode::Silent {
                watchers.insert(agent);
            }
        }
    }
    watchers
}

// Re-read standing at the heard row's own place, including a private thread's audience.
// NEED[ROSTER-HOST]: the roster alone cannot appoint a host or a writer's companion.
fn room_values(
    body: &RoomBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    row: &Row,
    post: &PostedTurn,
) -> Result<Asked<RoomValues<Id>>, Refusal> {
    let turn = &post.turn;
    let query = ScopeRosterQuery {
        of: turn.room,
        within: Window { from: Some(cx.at), until: None },
        labels: false,
    };
    let input = ActInput {
        place: Some(row.place),
        args: encode(&query),
        ..ActInput::default()
    };
    let bytes = match core.call_verb(&READ_ROSTER, &input.encode()) {
        InnerCall::Done(bytes) => bytes,
        InnerCall::DoneNotAtHand(_) => return Ok(Asked::Absent),
        InnerCall::Held(held) => return Ok(Asked::Held(held)),
        InnerCall::Refused(refusal) => return Err(refusal),
    };
    let roster: Option<ScopeRoster> = postcard::from_bytes(&bytes).map_err(|_| {
        super::unreadable("the roster's answer does not decode as Option<ScopeRoster>")
    })?;
    let Some(roster) = roster else {
        return Ok(Asked::Absent);
    };
    let wakeable = roster::standing_agents(&roster);
    let speaker_is_human = roster.member(&turn.author).is_none_or(|m| !m.agent);
    let named_agents: Vec<Id> = turn
        .addressed_to
        .iter()
        .copied()
        .filter(|id| wakeable.contains(id))
        .collect();
    let named_facets = if named_agents.is_empty() {
        BTreeMap::new()
    } else {
        match named_facets(core, row, turn)? {
            Asked::Values(facets) => facets,
            Asked::Absent => return Ok(Asked::Absent),
            Asked::Held(held) => return Ok(Asked::Held(held)),
        }
    };
    let explicitly_addressed = !turn.addressed_to.is_empty();
    let thread_participants = if post.end == forms_talk::End::Complete
        && turn.thread.is_some()
        && !explicitly_addressed
    {
        post.participants.iter().copied().filter(|id| *id != turn.author).collect()
    } else {
        BTreeSet::new()
    };
    let answers_turn_of = if speaker_is_human {
        answered_author(view, core, row, post).filter(|id| wakeable.contains(id))
    } else {
        None
    };
    let task_holders = open_holders(cx, core, row, post)
        .into_iter()
        .filter(|id| wakeable.contains(id))
        .collect();
    Ok(Asked::Values(RoomValues {
        explicitly_addressed,
        thread_participants,
        watchers: watchers(body, cx, core, row, &wakeable),
        wakeable,
        speaker_is_human,
        named_agents,
        named_facets,
        answers_turn_of,
        task_holders,
        unnamed_wake: UnnamedWake::Nobody,
        host: None,
        writers_companion: None,
    }))
}

/// `room.heard`: one stretch of committed changes of turns. Answering acknowledges the stretch, so a row that is no
/// turn as `talk` posts one is passed over and stops nothing.
pub(crate) fn heard(
    body: &RoomBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    input: &[u8],
) -> Result<Answer, Refusal> {
    let heard = HeardChanges::read(input)?;
    let mut stretch = Vec::new();
    // Every turn read, and where its row stands.
    let mut stands_at = BTreeMap::new();
    for change in &heard.changes {
        // A turn is written once: only a new row wakes. An archive or an erase of a turn wakes nobody, and this
        // pack keeps no row of its own about a turn that it would have to drop here (a claim goes with its turn).
        if change.kind != TABLE_TURN || change.how != HeardHow::Written {
            continue;
        }
        let Some(row) = view.get(&change.key) else { continue };
        let Some(post) = posted_turn(&change.key, &row) else { continue };
        let turn = &post.turn;
        stands_at.insert(turn.id, (change.key.clone(), row.place, turn.room, turn.thread));
        let room = match room_values(body, cx, view, core, &row, &post)? {
            Asked::Values(room) => room,
            Asked::Absent => continue,
            Asked::Held(held) => return Ok(Answer::waiting_on(held)),
        };
        let stands_in = (turn.room, turn.thread);
        stretch.push(HeardTurn { turn: turn.id, stands_in, speaker: turn.author, room });
    }
    let wakes = wakes_of_a_stretch(&stretch).map_err(|_| over_bound("a turn names more people than one reading takes (4096)"))?;
    let mut asked = 0;
    for wake in &wakes {
        let (key, place, room, thread) = &stands_at[&wake.turn];
        let line = match (wake.cause, thread) {
            // Dispatch carries a line as a table and opaque key bytes, not a string.
            (WakeCause::ThreadParticipant, Some(root)) => {
                let label = format!(
                    "thread_reply room={} thread={} turn={}",
                    room.to_hex(),
                    root.to_hex(),
                    wake.turn.to_hex()
                );
                Some(RowKey::new(TABLE_TURN, label.into_bytes()))
            }
            _ => None,
        };
        // The wake is asked at the place of its cause row; its id is the fingerprint of the agent, its facet
        // and the cause, so a turn heard twice gives no second wake.
        let cause = Cause {
            kind: TABLE_TURN,
            row: key.clone(),
        };
        let args = WakeArgs {
            agent: wake.agent,
            cause,
            line,
            class: None,
            job: None,
            from: None,
            facet_id: wake.facet_id.clone(),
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

/// Settle the line even when a claim is optional: its holder has a ground that a
/// released claimant does not. The slot check still applies to every `once_for`.
fn post_line<'a>(
    cx: &'a ActContext,
    view: &dyn View,
    placing: &TurnPlacing,
    target: Option<Id>,
    required: bool,
) -> (PostRead<'a, Id>, Option<Id>) {
    let Some(turn) = target else {
        return (PostRead::NoOnceFor, None);
    };
    let agent = &cx.actor.id;
    let read = line_rows(view, &cx.place, &turn).and_then(|rows| {
        // Sealing can change which agent holds the line only if claims compete.
        // The scope below depends on the actor's own live generations, not the seal.
        let mut claimants = rows.iter().filter(|r| !r.frees).map(|r| r.agent);
        let competing = claimants.next().is_some_and(|a| claimants.any(|b| b != a));
        let answered_by = if competing {
            RoomTurns::read(view, &cx.place, placing.room, None)
                .answerers
                .remove(&turn)
                .unwrap_or_default()
        } else {
            BTreeSet::new()
        };
        line_of(&rows, &answered_by).map(|line| (rows, line))
    });
    let Ok((rows, line)) = read else {
        return (PostRead::LineOverCeiling, None);
    };
    let holder = match line {
        Line::Held { holder, .. } => Some(holder),
        Line::Free { .. } => None,
    };
    let Some(slot) = placing.once_for else {
        return (PostRead::NoOnceFor, holder);
    };
    let freed: BTreeSet<_> = rows
        .iter()
        .filter(|row| row.frees && row.agent == *agent)
        .map(|row| row.generation)
        .collect();
    let claimed_scope = rows
        .iter()
        .filter(|row| !row.frees && row.agent == *agent)
        .filter(|row| !freed.contains(&row.generation))
        .max_by_key(|row| row.generation)
        .map(|row| row.scope);
    let post = PostOnALine {
        agent,
        scope: slot.scope,
        claimed_scope,
        claim_before_speaking: required,
    };
    (PostRead::OnALine(line, post), holder)
}

fn in_thread(turn: &StampedTurn, thread: Option<Id>) -> bool {
    turn.thread == thread || (turn.thread.is_none() && thread == Some(turn.id))
}

/// Only stamped history counts, not the agent's own proposed addressees. A before
/// hook has no CoreCalls: no project seat, host or companion is inferred here.
fn may_speak(
    body: &RoomBody,
    cx: &ActContext,
    view: &dyn View,
    placing: &TurnPlacing,
    target: Option<Id>,
    holder: Option<Id>,
) -> bool {
    let agent = cx.actor.id;
    let thread = placing.thread;
    let card = CardRef {
        room: placing.room,
        thread,
        agent,
    };
    let answered = target
        .and_then(|id| turn_for_post(view, &cx.place, placing.room, thread, id))
        .filter(|turn| in_thread(turn, thread));
    let takes_part = answered
        .as_ref()
        .is_some_and(|turn| holder == Some(agent) || turn.author == agent);
    let mut answer = answered.as_ref().map(|turn| AnsweredTurn {
        in_this_room: true,
        speaker: ActorClass::Neither,
        named: turn
            .addressed_to
            .iter()
            .map(|&id| (id, ActorClass::Neither))
            .collect(),
        task_holders: BTreeSet::new(),
        claim_holder: holder,
    });
    let offer_accepted = offer::accepted(cx, view, &card);
    let posture = body.posture_here(cx);
    let admits = |answers: Option<&AnsweredTurn<Id>>, takes_part| {
        let facts = SpeechFacts {
            offer_accepted,
            answers,
            home_project_leader: None,
            posture,
            hosts_room: false,
            takes_part,
        };
        speech_grounds::ground_to_speak(&agent, &facts).is_some()
    };
    if admits(answer.as_ref(), takes_part) {
        return true;
    }
    // Check the other named turns by key before looking for an older invitation.
    if posture.may_chime() {
        let participated = |turn: &StampedTurn| {
            in_thread(turn, thread) && (turn.author == agent || turn.addressed_to.contains(&agent))
        };
        let mut nearby = placing
            .head
            .into_iter()
            .chain(thread)
            .filter(|id| Some(*id) != target);
        if nearby.any(|id| {
            turn_for_post(view, &cx.place, placing.room, thread, id)
                .as_ref()
                .is_some_and(participated)
        }) || any_turn(view, &cx.place, placing.room, participated)
        {
            return admits(answer.as_ref(), true);
        }
    }
    // Only an assignment from this turn's thread counts.
    let origin = answered
        .as_ref()
        .map(|t| t.thread.unwrap_or(t.id))
        .or(thread);
    if let Some(origin) = origin
        && task::holds(view, &cx.place, origin, agent)
    {
        let facts = answer.get_or_insert_with(|| AnsweredTurn {
            in_this_room: true,
            speaker: ActorClass::Neither,
            named: Vec::new(),
            task_holders: BTreeSet::new(),
            claim_holder: holder,
        });
        facts.task_holders.insert(agent);
        return admits(Some(facts), takes_part);
    }
    false
}

/// `room.guard_speech`, before `talk.turn.post` and `talk.stream.begin`. The Gate
/// selects Agent alone; human posts, including the Owner's, never run this hook.
pub(crate) fn guard_speech(
    body: &RoomBody,
    cx: &ActContext,
    view: &dyn View,
    point: &HookPoint,
) -> HookOutcome {
    if cx.actor.kind != HolderKind::Person {
        return HookOutcome::Continue;
    }
    let required = body
        .setting(cx, &keys::CLAIM_BEFORE_SPEAKING)
        .as_bool()
        .unwrap_or(true);
    let frame = postcard::from_bytes::<ActInput>(&point.args);
    let args = frame.as_ref().map_or(point.args.as_slice(), |frame| frame.args.as_slice());
    // Both verbs' arguments begin with the whole placing.
    let Ok((placing, _)) = postcard::take_from_bytes::<TurnPlacing>(args) else {
        return skip(view, SkipFor::Unreadable);
    };
    if required && placing.once_for.is_none() {
        return skip(view, SkipFor::NoOnceFor);
    }
    let target = post_target(view, &cx.place, &placing);
    let (read, holder) = post_line(cx, view, &placing, target, required);
    if let Some(reason) = guard_agent_post(&read, required) {
        return skip(view, reason);
    }
    if may_speak(body, cx, view, &placing, target, holder) {
        HookOutcome::Continue
    } else {
        HookOutcome::Skip {
            reason: format!(
                "{}: the agent has no ground to speak in this thread",
                words::NOT_IN_THREAD
            ),
        }
    }
}

fn skip(view: &dyn View, why: SkipFor<Id>) -> HookOutcome {
    let lets_through = format!(
        "the key {} lets a post through",
        keys::CLAIM_BEFORE_SPEAKING
    );
    let reason = match why {
        SkipFor::SlotScope => format!(
            "{}: the post's once_for is not in the scope of the slot its claim answered with",
            words::SLOT_SCOPE
        ),
        SkipFor::NoOnceFor => format!(
            "{}: the post lacks once_for in the scope of its slot; call room.claim and post with the once_for it answers ({lets_through})",
            words::SLOT_SCOPE
        ),
        SkipFor::Unreadable => format!(
            "{}: the post's arguments do not read as the head of a post ({lets_through})",
            words::INPUT_UNREADABLE
        ),
        SkipFor::LineOverCeiling => format!(
            "{}: the line of the turn it answers holds more rows than one read takes (4096) ({lets_through})",
            words::OVER_BOUND
        ),
        SkipFor::LineHeld(None) => format!(
            "{}: the agent does not hold the line of the turn it answers; call room.claim first ({lets_through})",
            words::LINE_HELD
        ),
        SkipFor::LineHeld(Some(holder)) if super::shown(view, holder) => format!(
            "{}: the line of the turn it answers is held by {}",
            words::LINE_HELD,
            holder.to_hex()
        ),
        SkipFor::LineHeld(Some(_)) => format!(
            "{}: the line of the turn it answers is held by an agent this act is not shown",
            words::LINE_HELD
        ),
    };
    HookOutcome::Skip { reason }
}
