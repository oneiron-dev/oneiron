//! The pack `seatattach`: a seat of `agent-dispatch` for a harness that runs outside the vault (a person's own coding
//! tool, another agent program). The person who holds an agent ATTACHES a harness on one machine; the dispatcher's
//! try for that agent is handed to the attachment (the port `dispatch.seat`), and the harness takes the try's wakes,
//! acknowledges them and hands back how the try ended. The pack carries wakes and results, not the work.
//!
//! NOT BUILT, on purpose: a harness's calls of other verbs as the agent's acts (need G34, an open card of the
//! Owner's) and the proof that a connection is the attached agent's (need SEAT-1). Today the "harness" is the
//! attaching person's own calls of take, ack and result, and this pack claims no proof of a harness's identity.

pub mod body;
pub mod declaration;
pub mod forms;
pub mod lease;

pub use body::{SeatAttach, body};
pub use declaration::declaration;

use core_pack_api::base::register::Name;

pub const PACK: Name = Name::new("seatattach");

/// The harness calls and the three operations of the seat port.
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    use forms::*;

    w.form::<AttachArgs>(names::ATTACH_ARGS);
    w.form::<Attached>(names::ATTACHED);
    w.form::<AgentArgs>(names::AGENT_ARGS);
    w.form::<Detached>(names::DETACHED);
    w.form::<TakeArgs>(names::TAKE_ARGS);
    w.form::<WakesTaken>(names::WAKES_TAKEN);
    w.form::<AliveArgs>(names::ALIVE_ARGS);
    w.form::<Alive>(names::ALIVE);
    w.form::<AckArgs>(names::ACK_ARGS);
    w.form::<Acked>(names::ACKED);
    w.form::<ResultArgs>(names::RESULT_ARGS);
    w.form::<ResultTaken>(names::RESULT_TAKEN);
    w.form::<()>(names::SEAT_NOTHING);
    w.form::<SeatDescribed>(names::SEAT_DESCRIBED);
    w.form::<SeatRun>(names::SEAT_RUN);
    w.form::<SeatEnded>(names::SEAT_ENDED);
    w.form::<SeatNote>(names::SEAT_NOTE);
    w.form::<SeatNoted>(names::SEAT_NOTED);
}

pub mod verbs {
    use core_pack_api::base::register::Name;
    /// A person who holds the agent attaches a harness here, on this machine.
    pub const ATTACH: Name = Name::new("seatattach.attach");
    /// The attachment ends; a try it carries ends as "seat gone".
    pub const DETACH: Name = Name::new("seatattach.detach");
    /// The carried try's wakes (ids) from a cursor on, one page at a time. A plain read: it refuses nothing of an
    /// idle seat and leaves no row.
    pub const TAKE: Name = Name::new("seatattach.wakes.take");
    /// The harness's keep-alive WHILE IT WORKS ON A TRY: a read that is RECORDED in `seatattach.alive_log`, answered
    /// only while that try of the agent is carried here (refused, and so leaving no row, otherwise). A harness that
    /// calls as the agent keeps calling it until its result is answered (not held): only then may it stop.
    pub const ALIVE: Name = Name::new("seatattach.alive");
    /// The wakes the harness took, by id; a repeat marks nothing. An ack before the result renews the lease; after
    /// the result it changes nothing.
    pub const ACK: Name = Name::new("seatattach.wakes.ack");
    /// How the harness's try ended and the streams it left; a repeat changes nothing.
    pub const RESULT: Name = Name::new("seatattach.result");
    /// The entry of `dispatch.seat.describe`.
    pub const SEAT_DESCRIBE: Name = Name::new("seatattach.seat.describe");
    /// The entry of `dispatch.seat.run`: the try is handed to the attachment, and answered at a later try.
    pub const SEAT_RUN: Name = Name::new("seatattach.seat.run");
    /// The entry of `dispatch.seat.note`: a write of reversible work, as the port's names declare it; it writes nothing.
    pub const SEAT_NOTE: Name = Name::new("seatattach.seat.note");
}

pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One attachment of an agent on this machine; key: the agent's stored id, then `/attachment`.
    pub const ATTACHMENT: Name = Name::new("seatattach.attachment");
    /// The Gate's row of each answered `seatattach.alive` (`ReadLogged`, keyed by the act). Every hand-over and every
    /// detach of that agent copies the newest into the attachment and deletes all of that agent's rows in its write.
    pub const ALIVE_LOG: Name = Name::new("seatattach.alive_log");
    /// The person row of the core whose erase takes the attachment with it.
    pub const PERSON: Name = Name::new("people.person");
}

pub mod keys {
    use core_pack_api::base::register::Name;
    /// Wakes in one take (`// CHOICE[DISP-8]`: the old bridge's 256 pending wakes are a page size, never a drop).
    pub const WAKES_PAGE: Name = Name::new("seatattach.wakes.page");
    /// How long a carried try waits for the harness's next recorded `alive`, ack or result before it ends as "seat gone", in
    /// milliseconds (`CHOICE[SEATATTACH-lease]`: no old wait stands behind it).
    pub const LEASE_MS: Name = Name::new("seatattach.lease_ms");
    /// How many tries that ended here with no try of the dispatcher answered so yet are kept with their end
    /// (`CHOICE[SEATATTACH-ended-kept]`); while they fill it a new run is given back. Not set by default: any number.
    pub const ENDED_KEPT: Name = Name::new("seatattach.ended_kept");
}

pub mod words {
    use core_pack_api::base::register::Name;
    pub const ATTACHED: Name = Name::new("seatattach.attached");
    pub const DETACHED: Name = Name::new("seatattach.detached");
    pub const TAKEN: Name = Name::new("seatattach.taken");
    pub const ENDED: Name = Name::new("seatattach.ended");
    /// No attachment of that agent stands here, or the caller is neither its attacher nor the agent.
    pub const NOT_ATTACHED: Name = Name::new("seatattach.not_attached");
    /// The dispatcher's try names an agent no harness is attached for on this machine ("no seat here").
    pub const AGENT_NOT_NAMED_HERE: Name = Name::new("seatattach.agent_not_named_here");
    /// Another person's attachment of that agent stands here.
    pub const ATTACHED_BY_ANOTHER: Name = Name::new("seatattach.attached_by_another");
    /// An ack, a result or an `alive` names a try the attachment does not carry, or a hand-over
    /// names an older try of a run this seat answered with its end. Passing `wrap_at` takes effect
    /// at hand-over; while the try is carried, all three calls still land.
    pub const NOT_THIS_TRY: Name = Name::new("seatattach.not_this_try");
    /// The attach names an id the act's view shows no person for at this place.
    pub const NO_SUCH_AGENT: Name = Name::new("seatattach.no_such_agent");
    /// A re-attach of a STANDING attachment that carries a try (its result, its lease or a detach ends it first).
    pub const TRY_CARRIED: Name = Name::new("seatattach.try_carried");
    /// The try ended because its harness made no recorded `alive`, ack or result within `seatattach.lease_ms`, its run
    /// passed its `wrap_at` with no result, or it was detached.
    pub const SEAT_GONE: Name = Name::new("seatattach.seat_gone");
    pub const UNREADABLE: Name = Name::new("seatattach.unreadable");
}

/// The names of `agent-dispatch` this pack fills, spelt as its names file writes them.
pub mod outside {
    use core_pack_api::base::register::Name;
    // NAMES[agent-dispatch]
    pub const DISPATCH_SEAT: Name = Name::new("dispatch.seat");
    pub const DISPATCH_SEAT_DESCRIBE: Name = Name::new("dispatch.seat.describe");
    pub const DISPATCH_SEAT_RUN: Name = Name::new("dispatch.seat.run");
    pub const DISPATCH_SEAT_NOTE: Name = Name::new("dispatch.seat.note");
}

/// The one effect of the pack's writes: its own attachment rows, unguarded.
pub const ATTACHMENT_ROWS: Name = Name::new("seatattach.attachment_rows");

/// The label a harness's streams carry when the dispatcher keeps them (`dispatch.exhaust`, not built there yet).
pub const STREAM_OUTSIDE_TOOL: Name = Name::new("seatattach.outside_tool");

#[cfg(test)]
mod tests;
