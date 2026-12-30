//! Scan the room from one lead's cursor, retaining ids rather than whole pages of turns,
//! and choose what the batch is for: the Owner's words to this lead before any other turn.

use super::Call;
use super::kept::{self, owner_words};
use crate::forms::{
    End, RoomAfter, TurnMark, TurnSeen, WAKE_ADMIT_MAX, WAKE_PINGS_MAX, WakeFilter, WakeGate,
    WakePing,
};
use crate::kept_forms::{turn_of, turn_row_key};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::View;
use std::collections::BTreeSet;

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
fn passes(
    call: &Call<'_>,
    room: Id,
    lead: Id,
    filter: &WakeFilter,
    admitted: &BTreeSet<Id>,
    turn: &TurnSeen,
    owners_words: bool,
) -> bool {
    if admitted.contains(&turn.turn)
        || turn.row.addressed_to.contains(&lead)
        || turn.row.mark == Some(TurnMark::JobEnd)
        || (filter.gate == WakeGate::MentionsAndOwner && owners_words)
    {
        return true;
    }
    turn.row.thread.is_some_and(|trunk| {
        call.view
            .get(&turn_row_key(room, trunk))
            .and_then(|row| turn_of(&row))
            .is_some_and(|(trunk, ..)| trunk.author == lead)
    })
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
    let eligible =
        |turn: &TurnSeen| turn.row.author != lead && turn.end == End::Complete && !taken(turn.turn);
    let owners: BTreeSet<Id> = match filter {
        Some(_) => call.core.owners().unwrap_or_default().into_iter().collect(),
        None => BTreeSet::new(),
    };
    let admitted: BTreeSet<Id> = filter
        .map(|f| f.admit.iter().take(WAKE_ADMIT_MAX).copied().collect())
        .unwrap_or_default();
    let mut seen = 0;
    let mut due = None;
    let mut newest = None;
    let mut first_at = None;
    let mut newest_at = None;
    let mut pings = Vec::new();
    let mut took = Vec::new();
    let mut others = Vec::new();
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
            // Judged for the lead. The sources on the page itself are for its reader, the carrier.
            let sources: BTreeSet<Id> = owner_words::sources(call, lead, &turns)
                .into_iter()
                .map(|source| source.turn)
                .collect();
            for turn in turns.into_iter().filter(eligible) {
                if let Some(filter) = filter
                    && !passes(
                        call,
                        room,
                        lead,
                        filter,
                        &admitted,
                        &turn,
                        sources.contains(&turn.turn),
                    )
                {
                    pings.push(WakePing {
                        turn: turn.turn,
                        author: turn.row.author,
                        owner: owners.contains(&turn.row.author),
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
                if sources.contains(&turn.turn) {
                    took.push(turn.turn);
                } else {
                    others.push(turn.turn);
                }
                due = Some(match turn.row.mark {
                    Some(TurnMark::JobEnd) => "a job's end in the room",
                    _ => "an answer in the room",
                });
            }
        },
    )?;
    if !took.is_empty() && !others.is_empty() {
        due = Some("the Owner's words in the room");
    }
    took.append(&mut others);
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
