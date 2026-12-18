//! Scan the room from one lead's cursor, retaining ids rather than whole pages of turns.

use super::kept::{self, Ask, ReadAsk};
use super::{Call, refuse};
use crate::forms::{End, ReadRoomArgs, RoomAfter, RoomFrom, RoomPage, TurnMark, TurnSeen};
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;

pub(super) struct RoomBatch {
    pub read_on: Option<RoomAfter>,
    pub seen: usize,
    pub due: Option<String>,
    pub took: Vec<Id>,
}

pub(super) fn since(
    call: &Call<'_>,
    room: Id,
    lead: Id,
    mut read_on: Option<RoomAfter>,
    page: usize,
    taken: impl Fn(Id) -> bool,
) -> Result<RoomBatch, Refusal> {
    let eligible =
        |turn: &TurnSeen| turn.row.author != lead && turn.end == End::Complete && !taken(turn.turn);
    let mut seen = 0;
    let mut due = None;
    let mut took = Vec::new();
    loop {
        let ask = ReadRoomArgs {
            room,
            after: read_on.map(RoomFrom::Read),
            rows: Some(page as u32),
            order: None,
            limit: None,
        };
        let answer = kept::keep(call, Ask::Read(ReadAsk::Room(ask), page))?;
        let got: RoomPage = postcard::from_bytes(&answer.output).map_err(|_| {
            refuse(
                words::INPUT_UNREADABLE,
                "a page of the room does not read back".into(),
            )
        })?;
        seen += got.turns.len();
        for turn in got.turns.into_iter().filter(eligible) {
            took.push(turn.turn);
            due = Some(match turn.row.mark {
                Some(TurnMark::JobEnd) => "a job's end in the room",
                _ => "an answer in the room",
            });
        }
        // The final page can end in an ineligible turn, or have no turns at all.
        read_on = got.read_on.or(read_on);
        let Some(next) = got.next_after else { break };
        read_on = Some(next);
    }
    Ok(RoomBatch {
        read_on,
        seen,
        due: due.map(str::to_owned),
        took,
    })
}
