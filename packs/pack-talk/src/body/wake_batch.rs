//! Scan the room from one lead's cursor, retaining ids rather than whole pages of turns,
//! and choose what the batch is for: the Owner's words to this lead before any other turn.

use super::Call;
use super::kept::{self, owner_words};
use crate::forms::{End, RoomAfter, TurnMark, TurnSeen};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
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
}

pub(super) fn since(
    call: &Call<'_>,
    room: Id,
    lead: Id,
    read_on: Option<RoomAfter>,
    page: usize,
    taken: impl Fn(Id) -> bool,
) -> Result<RoomBatch, Refusal> {
    let eligible =
        |turn: &TurnSeen| turn.row.author != lead && turn.end == End::Complete && !taken(turn.turn);
    let mut seen = 0;
    let mut due = None;
    let mut newest = None;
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
                newest = Some(turn.turn);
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
    })
}
