//! Scan the room from one lead's cursor, retaining ids rather than whole pages of turns,
//! and choose what the batch is for: the Owner's words to this lead before any other turn.

use super::Call;
use super::kept::{self, owner_words};
use crate::forms::{
    End, RoomAfter, Turn, TurnMark, TurnSeen, WAKE_ADMIT_MAX, WAKE_PINGS_MAX, WakeFilter, WakeGate,
    WakePing,
};
use crate::kept_forms::{conversation_of, message_of, own_id, turn_of_in, turn_row_key_in};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::conversation::{ConversationId, TABLE_MESSAGE};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::View;
use std::collections::{BTreeMap, BTreeSet};

/// Upper bound of turn ids recorded in `WakeMark::took` (`finish_take` / `guarded_claim` truncate to 64).
const MAX_TOOK: usize = 64;

pub(super) struct RoomBatch {
    pub read_on: Option<RoomAfter>,
    pub seen: usize,
    pub due: Option<String>,
    /// The Owner's words to the lead, then the other turns, each in the room's order.
    /// The first is the cause of the take, whatever a summary cuts from the end.
    pub took: Vec<Id>,
    /// The newest due turn in the room's order, whichever turn is the cause: the due
    /// token names it, so work that arrives after a read always changes the token.
    pub newest: Option<Id>,
    /// The moments of the first and the newest due turn (the settle debounce reads them).
    pub first_at: Option<Moment>,
    pub newest_at: Option<Moment>,
    /// Under a gate: the turns it kept from waking the lead, oldest first, at most [`WAKE_PINGS_MAX`].
    pub pings: Vec<WakePing>,
}

/// Whether a turn passes a lane's gate: it addresses the lead, it is a job's end, it sits in a thread whose trunk is
/// the lead's own turn, the host admitted it, or (under [`WakeGate::MentionsAndOwner`]) it is the Owner's words to the
/// lead (`owner_words::sources`: addressed to nobody or to the lead).
#[allow(clippy::too_many_arguments)]
fn passes(
    call: &Call<'_>,
    conv: ConversationId,
    room: Id,
    lead: Id,
    filter: &WakeFilter,
    admitted: &BTreeSet<Id>,
    turn_id: Id,
    turn: &Turn,
    owners_words: bool,
    trunk_authors: &mut BTreeMap<Id, Option<Id>>,
) -> bool {
    if admitted.contains(&turn_id)
        || turn.addressed_to.contains(&lead)
        || turn.mark == Some(TurnMark::JobEnd)
        || (filter.gate == WakeGate::MentionsAndOwner && owners_words)
    {
        return true;
    }
    turn.thread.is_some_and(|trunk| {
        *trunk_authors.entry(trunk).or_insert_with(|| {
            call.view
                .get(&turn_row_key_in(conv, trunk))
                .and_then(|row| turn_of_in(&row, room, conv))
                .map(|(t, ..)| t.author)
        }) == Some(lead)
    })
}

fn turn_end_and_texts(
    call: &Call<'_>,
    conv: ConversationId,
    id: Id,
    turn_end: End,
    keep_texts: bool,
) -> (End, Vec<String>) {
    let prefix = turn_row_key_in(conv, id).key;
    if !keep_texts {
        let mut last: Option<(u32, Id, End)> = None;
        for (key, row) in call.view.scan(&TABLE_MESSAGE, &prefix) {
            let (Some(mid), Some((body, _, _))) = (own_id(&key), message_of(&row)) else {
                continue;
            };
            if body.turn != id {
                continue;
            }
            let end = body.end.unwrap_or(End::Incomplete);
            if last.is_none_or(|(o, m, _)| (body.order, mid) >= (o, m)) {
                last = Some((body.order, mid, end));
            }
        }
        return (last.map_or(turn_end, |(_, _, end)| end), Vec::new());
    }
    let mut held: Vec<(u32, Id, String, End)> = Vec::new();
    for (key, row) in call.view.scan(&TABLE_MESSAGE, &prefix) {
        let (Some(mid), Some((body, text, _))) = (own_id(&key), message_of(&row)) else {
            continue;
        };
        if body.turn != id {
            continue;
        }
        held.push((body.order, mid, text, body.end.unwrap_or(End::Incomplete)));
    }
    held.sort_by_key(|(order, mid, _, _)| (*order, *mid));
    let end = held.last().map_or(turn_end, |(_, _, _, end)| *end);
    let texts = held.into_iter().map(|(_, _, text, _)| text).collect();
    (end, texts)
}

pub(super) fn since(
    call: &Call<'_>,
    room: Id,
    lead: Id,
    read_on: Option<RoomAfter>,
    page: usize,
    taken: impl Fn(Id) -> bool,
    filter: Option<&WakeFilter>,
) -> Result<RoomBatch, Refusal> {
    let conv = conversation_of(room);
    let admitted: BTreeSet<Id> = filter
        .map(|f| f.admit.iter().take(WAKE_ADMIT_MAX).copied().collect())
        .unwrap_or_default();
    let mut trunk_authors: BTreeMap<Id, Option<Id>> = BTreeMap::new();
    let mut seen = 0;
    let mut due = None;
    let mut newest = None;
    let mut first_at = None;
    let mut newest_at = None;
    let mut pings = Vec::new();
    let mut took = Vec::new();
    let mut others = Vec::new();
    let mut saw_owner = false;
    let mut saw_other = false;

    // Indexed fast path: stream turns directly from the room index without building,
    // enriching, or round-tripping `RoomPage`s or `TurnSeen` vectors.
    let mut judge = owner_words::OwnerWordsJudge::new(call, lead);
    if let Some(next_read_on) = kept::walk_room_for_wake(call, room, read_on, page, |id, turn| {
        seen += 1;
        if turn.author == lead || taken(id) {
            return;
        }
        let maybe_owner = judge.might_be_owner(call, &turn);
        let (effective_end, texts) = turn_end_and_texts(call, conv, id, turn.end, maybe_owner);
        if effective_end != End::Complete {
            return;
        }
        let is_owner = maybe_owner
            && judge
                .classify_texts(
                    call,
                    id,
                    &turn,
                    texts.first().map(String::as_str),
                    texts.iter().map(String::as_str),
                )
                .is_some();
        if let Some(filter) = filter
            && !passes(
                call,
                conv,
                room,
                lead,
                filter,
                &admitted,
                id,
                &turn,
                is_owner,
                &mut trunk_authors,
            )
        {
            pings.push(WakePing {
                turn: id,
                author: turn.author,
                owner: judge.is_owner(turn.author),
                at: turn.at,
            });
            if pings.len() > WAKE_PINGS_MAX {
                pings.remove(0);
            }
            return;
        }
        newest = Some(id);
        first_at = Some(first_at.map_or(turn.at, |f: Moment| Moment(f.0.min(turn.at.0))));
        newest_at = Some(newest_at.map_or(turn.at, |n: Moment| Moment(n.0.max(turn.at.0))));
        if is_owner {
            saw_owner = true;
            if took.len() < MAX_TOOK {
                took.push(id);
            }
        } else {
            saw_other = true;
            if others.len() < MAX_TOOK {
                others.push(id);
            }
        }
        due = Some(match turn.mark {
            Some(TurnMark::JobEnd) => "a job's end in the room",
            _ => "an answer in the room",
        });
    })? {
        if saw_owner && saw_other {
            due = Some("the Owner's words in the room");
        }
        let remaining = MAX_TOOK.saturating_sub(took.len());
        took.extend(others.into_iter().take(remaining));
        return Ok(RoomBatch {
            read_on: next_read_on.or(read_on),
            seen,
            due: due.map(str::to_owned),
            took,
            newest,
            first_at,
            newest_at,
            pings,
        });
    }

    // Legacy unindexed fallback: keep exact paged behavior while bounding retained id vectors.
    let eligible =
        |turn: &TurnSeen| turn.row.author != lead && turn.end == End::Complete && !taken(turn.turn);
    let read_on = kept::for_each_wake_page(
        call,
        room,
        lead,
        read_on,
        page,
        &taken,
        |page_seen, turns| {
            seen += page_seen;
            if turns.is_empty() {
                return;
            }
            for turn in turns.into_iter().filter(eligible) {
                let start = turn.messages.first().and_then(|m| m.text.as_deref());
                let texts = turn.messages.iter().filter_map(|m| m.text.as_deref());
                let is_owner = judge
                    .classify_texts(call, turn.turn, &turn.row, start, texts)
                    .is_some();
                if let Some(filter) = filter
                    && !passes(
                        call,
                        conv,
                        room,
                        lead,
                        filter,
                        &admitted,
                        turn.turn,
                        &turn.row,
                        is_owner,
                        &mut trunk_authors,
                    )
                {
                    pings.push(WakePing {
                        turn: turn.turn,
                        author: turn.row.author,
                        owner: judge.is_owner(turn.row.author),
                        at: turn.row.at,
                    });
                    if pings.len() > WAKE_PINGS_MAX {
                        pings.remove(0);
                    }
                    continue;
                }
                newest = Some(turn.turn);
                first_at =
                    Some(first_at.map_or(turn.row.at, |f: Moment| Moment(f.0.min(turn.row.at.0))));
                newest_at =
                    Some(newest_at.map_or(turn.row.at, |n: Moment| Moment(n.0.max(turn.row.at.0))));
                if is_owner {
                    saw_owner = true;
                    if took.len() < MAX_TOOK {
                        took.push(turn.turn);
                    }
                } else {
                    saw_other = true;
                    if others.len() < MAX_TOOK {
                        others.push(turn.turn);
                    }
                }
                due = Some(match turn.row.mark {
                    Some(TurnMark::JobEnd) => "a job's end in the room",
                    _ => "an answer in the room",
                });
            }
        },
    )?;
    if saw_owner && saw_other {
        due = Some("the Owner's words in the room");
    }
    let remaining = MAX_TOOK.saturating_sub(took.len());
    took.extend(others.into_iter().take(remaining));
    Ok(RoomBatch {
        read_on,
        seen,
        due: due.map(str::to_owned),
        took,
        newest,
        first_at,
        newest_at,
        pings,
    })
}
