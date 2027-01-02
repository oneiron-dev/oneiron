//! The **agent-dispatch** pack (`dispatch`): starts one bound child run for an already admitted
//! agent definition (`dispatch.spawn`), drives queued tries (`dispatch.step`), coordinates
//! team starts and anchored verdicts (`dispatch.team.*`), records idempotent wakes
//! (`dispatch.wake`), gives an agent the wakes that wait for it
//! (`dispatch.inbox`), and advances a held task's current holder, or the agent a room's turn or a
//! note's edit request woke, through its own inside seat (`dispatch.advance`) over the
//! `dispatch.seat` port.

mod body;
mod declaration;
pub mod fork_forms;
pub mod forms;
pub(crate) mod room;

#[cfg(test)]
mod tests;

pub use body::{AgentDispatch, body};
pub use declaration::{VERSION, declaration};

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("dispatch");

/// Its kinds of row (private plain tables holding references and content-free cursor state only).
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// Repeat record per child run, keyed by the child id. Holds references only, never
    /// instruction or prompt text.
    pub const CHILD: Name = Name::new("dispatch.child");
    /// Content-free durable wakes and holder run cursors, read by the readers of their sources.
    pub const CURSOR: Name = Name::new("dispatch.cursor");
    /// Content-free Check-in ask notices recorded at the ask's place as the lineage source of ask wakes.
    pub const NOTICE: Name = Name::new("dispatch.notice");
    /// Private per-try stream references and unacknowledged wake ids.
    pub const EXHAUST: Name = Name::new("dispatch.exhaust");
    pub const TEAM_RUN: Name = Name::new("dispatch.team_run");
    pub const TEAM_OUTCOME: Name = Name::new("dispatch.team_outcome");
}

/// Its verbs: `dispatch.spawn`, `dispatch.step` (CoreOnly work entry), `dispatch.wake`,
/// `dispatch.advance`, the internal cursor transition, inbox, exhaust and seat operations.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const SPAWN: Name = Name::new("dispatch.spawn");
    pub const TEAM_VALIDATE: Name = Name::new("dispatch.team.validate");
    pub const TEAM_LAUNCH: Name = Name::new("dispatch.team.launch");
    pub const TEAM_RECORD_OUTCOME: Name = Name::new("dispatch.team.record_outcome");
    pub const STEP: Name = Name::new("dispatch.step");
    pub const WAKE: Name = Name::new("dispatch.wake");
    pub const ADVANCE: Name = Name::new("dispatch.advance");
    pub(crate) const CURSOR_MOVE: Name = Name::new("dispatch.cursor.move");
    pub const INBOX: Name = Name::new("dispatch.inbox");
    pub const EXHAUST: Name = Name::new("dispatch.exhaust");
    pub const SEAT_INFO: Name = Name::new("dispatch.seat_info");
    pub const SEAT_NOTE: Name = Name::new("dispatch.seat_note");
    /// Core-only entry filling `checkin.notifier checkin.notifier.send`.
    pub const NOTIFY: Name = Name::new("dispatch.notify");
}

/// The port this pack offers to seat fillers.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const SEAT: Name = Name::new("dispatch.seat");
    pub const SEAT_DESCRIBE: Name = Name::new("dispatch.seat.describe");
    pub const SEAT_RUN: Name = Name::new("dispatch.seat.run");
    pub const SEAT_NOTE: Name = Name::new("dispatch.seat.note");
}

/// Its declared effect (ungarded: private run bookkeeping rows only).
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const RUN_ROWS: Name = Name::new("dispatch.run_rows");
}

/// Its fingerprint purposes.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::base::register::Name;
    pub const RUN_ID: Purpose = Purpose::new("dispatch.run.id");
    pub const WAKE_ID: Purpose = Purpose::new("dispatch.wake.id");
    pub const HOLDER_RUN_ID: Purpose = Purpose::new("dispatch.holder_run.id");
    pub const TEAM_RUN_ID: Purpose = Purpose::new("dispatch.team_run.id");
    pub const TEAM_OUTCOME_ID: Purpose = Purpose::new("dispatch.team_outcome.id");
    pub const ALL: [Name; 5] = [
        Name::new("dispatch.run.id"),
        Name::new("dispatch.wake.id"),
        Name::new("dispatch.holder_run.id"),
        Name::new("dispatch.team_run.id"),
        Name::new("dispatch.team_outcome.id"),
    ];
}

/// Error words declared by this pack.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const UNREADABLE: Name = Name::new("dispatch.unreadable");
    pub const NO_SUCH_AGENT: Name = Name::new("dispatch.no_such_agent");
    pub const SPAWN_CONFLICT: Name = Name::new("dispatch.spawn_conflict");
    pub const NOT_BUILT: Name = Name::new("dispatch.not_built");
    pub const SEAT_GAVE_BACK: Name = Name::new("dispatch.seat_gave_back");
    pub const SEAT_HELD: Name = Name::new("dispatch.seat_held");
    pub const SEAT_UNREADABLE: Name = Name::new("dispatch.seat_unreadable");
    pub const NOT_ALLOWED: Name = Name::new("dispatch.not_allowed");
    pub const CUT_RUN_REFUSED: Name = Name::new("dispatch.cut_run_refused");
    pub const NOT_WOKEN: Name = Name::new("dispatch.not_woken");
    pub const NOT_HOLDER: Name = Name::new("dispatch.not_holder");
    pub const STALE_ATTEMPT: Name = Name::new("dispatch.stale_attempt");
    pub const AMBIGUOUS_FACT: Name = Name::new("dispatch.ambiguous_fact");
    pub const EXPECTED_MISMATCH: Name = Name::new("dispatch.expected_mismatch");
    pub const NOT_DUE: Name = Name::new("dispatch.not_due");
    pub const RUN_BUSY: Name = Name::new("dispatch.run_busy");
    pub const RUN_ENDED: Name = Name::new("dispatch.run_ended");
    pub const OUTCOME_UNKNOWN: Name = Name::new("dispatch.outcome_unknown");
    pub const RECIPE_INVALID: Name = Name::new("dispatch.recipe_invalid");
    pub const SLIP_WIDENED: Name = Name::new("dispatch.slip_widened");
    pub const BUDGET_EXCEEDED: Name = Name::new("dispatch.budget_exceeded");
    pub const APPROVAL_REQUIRED: Name = Name::new("dispatch.approval_required");
    pub const NO_SUCH_TEAM_RUN: Name = Name::new("dispatch.no_such_team_run");
    pub const SELF_AGREEMENT_REFUSED: Name = Name::new("dispatch.self_agreement_refused");
    pub const ERRORS: [Name; 24] = [
        UNREADABLE,
        NO_SUCH_AGENT,
        SPAWN_CONFLICT,
        NOT_BUILT,
        SEAT_GAVE_BACK,
        SEAT_HELD,
        SEAT_UNREADABLE,
        NOT_ALLOWED,
        CUT_RUN_REFUSED,
        NOT_WOKEN,
        NOT_HOLDER,
        STALE_ATTEMPT,
        AMBIGUOUS_FACT,
        EXPECTED_MISMATCH,
        NOT_DUE,
        RUN_BUSY,
        RUN_ENDED,
        OUTCOME_UNKNOWN,
        RECIPE_INVALID,
        SLIP_WIDENED,
        BUDGET_EXCEEDED,
        APPROVAL_REQUIRED,
        NO_SUCH_TEAM_RUN,
        SELF_AGREEMENT_REFUSED,
    ];
}

/// Published names of outside verbs, kinds, packs, and error words this pack calls or hears.
pub mod outside {
    use core_pack_api::base::register::Name;
    /// Content-free, immutable deliveries heard from the artifacts pack.
    pub const REVIEW_DELIVERY: Name = Name::new("artifacts.review.batch.deliver");
    /// Content-free, immutable deliveries of edit requests on a note, heard from the notes pack.
    pub const NOTES_EDIT_DELIVERY: Name = Name::new("notes.edit_delivery");
    pub const AGENTDEF_RESOLVE: Name = Name::new("agentdef.resolve");
    pub const AGENTDEF_GET: Name = Name::new("agentdef.get");
    pub const AGENTDEF_MADE_FROM: Name = Name::new("agentdef.made_from");
    pub const AGENTDEF_SEAT_OF: Name = Name::new("agentdef.seat_of");
    /// What a facet of an agent runs on, where it may run; under the power `agentdef.get`.
    pub const AGENTDEF_FACET_RESOLVE: Name = Name::new("agentdef.facet.resolve");
    pub const AGENTDEF_OFF: Name = Name::new("agentdef.off");
    pub const AGENTDEF_RETIRED: Name = Name::new("agentdef.retired");
    pub const AGENTDEF_NO_SUCH_DEFINITION: Name = Name::new("agentdef.no_such_definition");
    pub const AGENTDEF_NO_SUCH_AGENT: Name = Name::new("agentdef.no_such_agent");
    pub const AGENTDEF_NO_SUCH_VERSION: Name = Name::new("agentdef.no_such_version");
    pub const TASKS_GET: Name = Name::new("tasks.get");
    pub const TASKS_FACT: Name = Name::new("tasks.fact");
    pub const LOOP_PACK: Name = Name::new("loop");
    /// The power that reads an agent's runs.
    pub const LOOP_STEPS: Name = Name::new("loop.steps");
    pub const MODEL_GENERATE_UNKEPT: Name = Name::new("model.generate.unkept");
    pub const MODEL_BIND: Name = Name::new("model.bind");
    pub const MODEL_ATTEMPT_FREE_UNKEPT: Name = Name::new("model.attempt.free.unkept");
    pub const BOARD_FRAME_PEEK: Name = Name::new("board.frame.peek");
    pub const RECALL_ASK: Name = Name::new("recall.ask");
    /// Code Mode's read of a program: a recall whose plan holds one, asked in the window of a run, runs it as this pack
    /// too, for this pack is on the way.
    pub const CODEMODE_VIEW: Name = Name::new("codemode.view");
    pub const CODEMODE_EXECUTE: Name = Name::new("codemode.execute");
    pub const CODEMODE_RESUME: Name = Name::new("codemode.resume");
    pub const NOTES_LIST: Name = Name::new("notes.list");
    pub const NOTES_CREATE: Name = Name::new("notes.create");
    /// The power that reads an edit request and the note's live head.
    pub const NOTES_BRIEF_VIEW: Name = Name::new("notes.brief.view");
    pub const NOTES_EDIT_REQUEST_READ: Name = Name::new("notes.edit_request.read");
    pub const NOTES_EDIT_REQUEST_ANSWER: Name = Name::new("notes.edit_request.answer");
    /// Under the power of [`NOTES_EDIT`].
    pub const NOTES_EDIT_REQUEST_APPLY: Name = Name::new("notes.edit_request.apply");
    pub const NOTES_EDIT: Name = Name::new("notes.edit");
    pub const NOTES_SUGGEST: Name = Name::new("notes.suggest");
    /// Under the power of [`NOTES_SUGGEST`].
    pub const NOTES_SUGGESTION_WITHDRAW: Name = Name::new("notes.suggestion.withdraw");
    pub const TALK_TURN_POST: Name = Name::new("talk.turn.post");
    pub const TALK_READ_ROOM: Name = Name::new("talk.read.room");
    pub const TALK_READ_TURN: Name = Name::new("talk.read.turn");
    pub const TALK_READ_SPAN: Name = Name::new("talk.read.span");
}

/// Published deterministic child id function: derived from the proved asker and the explicit
/// repeat key (or the spawn act id when no repeat key is supplied).
pub fn child_id(asker: &Id, id_or_act: &Id) -> Id {
    Id::of(
        purposes::RUN_ID,
        &[&asker.to_stored(), &id_or_act.to_stored()],
    )
}

/// Published deterministic wake id function: derived solely from `(agent, cause)`.
pub fn wake_id(agent: &Id, cause: &forms::Cause) -> Id {
    Id::of(
        purposes::WAKE_ID,
        &[
            &agent.to_stored(),
            cause.kind.as_str().as_bytes(),
            cause.row.table.as_str().as_bytes(),
            &cause.row.key,
        ],
    )
}

/// [`wake_id`] of the agent woken as one of its facets. With no facet it is the same id as before there were any.
pub fn facet_wake_id(agent: &Id, cause: &forms::Cause, facet_id: Option<&str>) -> Id {
    let Some(facet_id) = facet_id else {
        return wake_id(agent, cause);
    };
    Id::of(
        purposes::WAKE_ID,
        &[
            &agent.to_stored(),
            cause.kind.as_str().as_bytes(),
            cause.row.table.as_str().as_bytes(),
            &cause.row.key,
            b"facet",
            facet_id.as_bytes(),
        ],
    )
}

/// Published deterministic holder run id: stable for the proved actor, place, and accepted attempt.
pub fn holder_run_id(agent: &Id, place: &Place, attempt: &Id) -> Id {
    let place_bytes = postcard::to_allocvec(place).expect("place encodes");
    Id::of(
        purposes::HOLDER_RUN_ID,
        &[&agent.to_stored(), &place_bytes, &attempt.to_stored()],
    )
}

/// Published deterministic room-wake run id: stable and domain-separated for the proved actor,
/// place, room, and accepted Talk HEAD turn.
pub fn room_run_id(agent: &Id, place: &Place, room: &Id, turn: &Id) -> Id {
    let place_bytes = postcard::to_allocvec(place).expect("place encodes");
    Id::of(
        purposes::HOLDER_RUN_ID,
        &[
            b"room",
            &agent.to_stored(),
            &place_bytes,
            &room.to_stored(),
            &turn.to_stored(),
        ],
    )
}

/// [`room_run_id`] of one facet of the agent. With no facet it is the same id as before there were any.
pub fn facet_room_run_id(
    agent: &Id,
    place: &Place,
    room: &Id,
    turn: &Id,
    facet_id: Option<&str>,
) -> Id {
    let Some(facet_id) = facet_id else {
        return room_run_id(agent, place, room, turn);
    };
    let place_bytes = postcard::to_allocvec(place).expect("place encodes");
    Id::of(
        purposes::HOLDER_RUN_ID,
        &[
            b"room",
            &agent.to_stored(),
            &place_bytes,
            &room.to_stored(),
            &turn.to_stored(),
            b"facet",
            facet_id.as_bytes(),
        ],
    )
}

/// Published deterministic run id of a note's edit request: stable and domain-separated for the
/// proved actor, place, delivery, request, and note.
pub fn note_run_id(agent: &Id, place: &Place, delivery_id: &Id, request: &Id, note: &Id) -> Id {
    let place_bytes = postcard::to_allocvec(place).expect("place encodes");
    Id::of(
        purposes::HOLDER_RUN_ID,
        &[
            b"note",
            &agent.to_stored(),
            &place_bytes,
            &delivery_id.to_stored(),
            &request.to_stored(),
            &note.to_stored(),
        ],
    )
}

/// Walks every form the declaration names, once each, with its Rust type.
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w);
}
