//! The run of one edit request on a note: its delivery is the wake, its note the lineage. The words of the
//! request are read by the seat; here only who asked whom for what, and whether it still waits.

use super::cursor::{Origin, Run};
use super::movement::Sources;
use super::{Delivery, Start, Visit, call_read};
use crate::body::wake::note_delivery;
use crate::forms::{Cause, MessageClass};
use crate::{note_run_id, outside, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The arguments of `notes.edit_request.read`.
#[derive(Serialize)]
struct RequestNamed {
    request: Id,
}

/// The head of the answer of `notes.edit_request.read`, as far as the state of the request.
#[derive(Deserialize)]
#[expect(dead_code, reason = "the fields before the state are read past")]
struct RequestHead {
    request: Id,
    note: Id,
    by: Id,
    for_whom: Id,
    addressed: Id,
    instruction: String,
    mode: EditMode,
    follows: Option<Id>,
    written: Moment,
    state: RequestState,
}

#[derive(Deserialize)]
enum EditMode {
    Direct,
    Suggest,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
enum RequestState {
    Open,
    Suggested,
    Answered,
    Applied,
    Closed,
}

pub(super) fn run_advance_note(
    visit: &Visit<'_>,
    delivery_id: Id,
    request: Id,
    note: Id,
    expected: u64,
) -> Result<Answer, Refusal> {
    let Visit {
        cx,
        view,
        core,
        agent,
        ..
    } = *visit;
    let key = [agent.to_stored(), delivery_id.to_stored()].concat();
    let delivery = RowKey::new(outside::NOTES_EDIT_DELIVERY, key);
    let named = view
        .get(&delivery)
        .filter(|row| row.place == cx.place)
        .and_then(|row| note_delivery(&delivery.key, &row, agent))
        .filter(|found| found.request == request && found.note == note)
        .ok_or_else(|| {
            Refusal::new(
                words::NOT_WOKEN,
                "no delivery of this edit request stands for this agent at this place",
            )
        })?;
    let run = Run {
        id: note_run_id(&agent, &cx.place, &delivery_id, &request, &note),
        agent,
        place: cx.place,
        wake: delivery_id,
        cause: Cause {
            kind: outside::NOTES_EDIT_DELIVERY,
            row: delivery,
        },
        origin: Origin::Note {
            delivery_id,
            request,
            note,
        },
        facet_id: None,
    };
    let existing = match visit.begin(&run, expected)? {
        Start::Replay(answer) => return Ok(answer),
        Start::Send(existing) => existing,
    };
    let source = RowKey::by_id(TABLE_ENTITY, note);
    if view.get(&source).is_none() {
        return Err(Refusal::new(
            words::NOT_HOLDER,
            "the note is not shown to this caller",
        ));
    }
    let seen: RequestHead = call_read(
        core,
        &outside::NOTES_EDIT_REQUEST_READ,
        &RequestNamed { request },
    )?;
    if seen.request != request || seen.note != note || seen.addressed != agent {
        return Err(Refusal::new(
            words::AMBIGUOUS_FACT,
            "notes.edit_request.read disagrees with the delivery",
        ));
    }
    // A run that stands may have settled its request itself: the seat then ends it. None begins on such a request.
    if seen.state == RequestState::Closed
        || (existing.is_none() && seen.state != RequestState::Open)
    {
        return Err(Refusal::new(
            words::STALE_ATTEMPT,
            "the edit request does not wait for its agent any more",
        ));
    }
    let delivery = Delivery {
        class: MessageClass::FollowUp,
        caused_by: named.sender,
        line: Some(source.clone()),
    };
    visit.send(run, existing, expected, Sources::Note(&source), delivery)
}
