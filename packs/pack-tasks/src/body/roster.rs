//! Only a live seat in the task's own project qualifies someone to do its work.

use super::{Act, refuse};
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::{ActInput, HeldAct, InnerCall};

const READ_SEATS: Name = Name::new("project.read_seats");

/// The wire form inside `project.read_seats`'s `Option`. Parents confer no seats here.
#[derive(serde::Deserialize)]
struct Seats {
    lead: Option<Id>,
    board: Vec<Id>,
    members: Vec<Id>,
    _parents: Vec<Id>,
}

impl Act<'_> {
    /// A held read suspends the whole move, including any earlier drafts in a dispatch.
    pub(super) fn check_roster(&self, place: Place, who: Id) -> Result<Option<HeldAct>, Refusal> {
        let Axis::One(project) = place.project else {
            return Ok(None);
        };
        let input = ActInput {
            args: postcard::to_allocvec(&project).expect("a project id encodes"),
            ..ActInput::default()
        };
        let unreadable = || {
            refuse(
                words::ROW_UNREADABLE,
                "the project's seats could not be read",
            )
        };
        let output = match self.core.call_verb(&READ_SEATS, &input.encode()) {
            InnerCall::Done(output) => output,
            InnerCall::Held(held) => return Ok(Some(held)),
            InnerCall::Refused(refusal) => return Err(refusal),
            InnerCall::DoneNotAtHand(_) => return Err(unreadable()),
        };
        let Ok((Some(seats), [])) = postcard::take_from_bytes::<Option<Seats>>(&output) else {
            return Err(unreadable());
        };
        if seats.lead == Some(who) || seats.board.contains(&who) || seats.members.contains(&who) {
            return Ok(None);
        }
        Err(refuse(
            words::NOT_ON_ROSTER,
            "the person is not on the project's roster",
        ))
    }
}
