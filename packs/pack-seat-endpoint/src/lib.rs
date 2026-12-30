//! The pack `seatendpoint`: a seat of `agent-dispatch` for an agent behind a model endpoint the Owner configured.
//!
//! The endpoint is a `model.provider` row of `model-routing`, its slug a `model.offer` row there, bound to the role
//! [`ROLE`]. One try of the agent is ONE attempt at the one offer its definition names; what comes back is data,
//! handed to `agent-dispatch` as the try's exhaust. `// CHOICE[endpoint-through-model-routing]` (the brief, part 9):
//! no codec, no table of outside requests, no key, no kind and no Setting of this pack's own.

pub mod body;
pub mod declaration;
pub mod forms;

pub use body::{SeatEndpoint, body};
pub use declaration::declaration;

use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;

pub const PACK: Name = Name::new("seatendpoint");

/// The role of `model-routing` an Owner binds the endpoints of outside agents to (`model.roles` or a season's role).
/// An Owner marks each endpoint's offer as an outside agent (`OfferRow.outside_agent`): then no walk of any role hands a
/// call to it, and only the seat's attempt, which names the offer, reaches it.
pub const ROLE: &str = "seat_endpoint";

/// The forms of `seatendpoint.describe` and the three operations of `dispatch.seat`.
pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w)
}

/// The verbs: one read of this pack's own, and one entry per operation of `dispatch.seat`.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// The endpoints this seat can reach here, read through `model.offers`.
    pub const DESCRIBE: Name = Name::new("seatendpoint.describe");
    /// The entry of `dispatch.seat.describe`.
    pub const SEAT_DESCRIBE: Name = Name::new("seatendpoint.seat.describe");
    /// The entry of `dispatch.seat.run`: one try, one attempt.
    pub const SEAT_RUN: Name = Name::new("seatendpoint.seat.run");
    /// The entry of `dispatch.seat.note`.
    pub const SEAT_NOTE: Name = Name::new("seatendpoint.seat.note");
}

/// The names of the other packs this pack calls or fills, spelt as their names files write them.
pub mod outside {
    use core_pack_api::base::register::Name;
    // NAMES[agent-dispatch]
    pub const DISPATCH_SEAT: Name = Name::new("dispatch.seat");
    pub const DISPATCH_SEAT_DESCRIBE: Name = Name::new("dispatch.seat.describe");
    pub const DISPATCH_SEAT_RUN: Name = Name::new("dispatch.seat.run");
    pub const DISPATCH_SEAT_NOTE: Name = Name::new("dispatch.seat.note");
    // NAMES[agentdef]
    pub const AGENTDEF_GET: Name = Name::new("agentdef.get");
    /// Which definition, version, state and seat an admitted resident agent runs from.
    pub const AGENTDEF_SEAT_OF: Name = Name::new("agentdef.seat_of");
    /// `agentdef.seat_of`'s refusal when no definition at the call's place names the agent.
    pub const AGENTDEF_NO_SUCH_AGENT: Name = Name::new("agentdef.no_such_agent");
    /// What a run was started with, under the power of [`AGENTDEF_GET`]: a forked child's effective instructions.
    pub const AGENTDEF_RESOLVE: Name = Name::new("agentdef.resolve");
    /// The Gate's words for a verb not installed or not available on this machine.
    pub const NO_SUCH_VERB: Name = Name::new("gate.no_such_verb");
    pub const NOT_AVAILABLE_HERE: Name = Name::new("gate.not_available_here");
    // model-routing (landed)
    pub const MODEL_OFFERS: Name = Name::new("model.offers");
    /// The attempts whose answers the Gate does not keep: free or plan, and paid by use.
    pub const MODEL_ATTEMPT_FREE_UNKEPT: Name = Name::new("model.attempt.free.unkept");
    pub const MODEL_ATTEMPT_PAID_UNKEPT: Name = Name::new("model.attempt.paid.unkept");
    // NAMES[persona]: the kit that fills a definition's persona hole.
    pub const PERSONA_KIT_COMPILE: Name = Name::new("persona.kit.compile");
    /// Act power for compiling another person's (the agent's) persona kit inside a try.
    pub const PERSONA_POWER_KIT_COMPILE: Name = Name::new("persona.power.kit.compile");
    /// The attempt's word when a request may have left and its answer is not at hand: do not send again without looking.
    pub const MODEL_NOT_CONFIRMED: Name = Name::new("model.not_confirmed");
}

/// The words the pack answers with: receipt words, and the words a try ends `Failed` with.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const ANSWERED: Name = Name::new("seatendpoint.answered");
    /// The endpoint answered without its person: the definition named a persona hole, but
    /// the compiler was unavailable or its kit served no row.
    pub const ANSWERED_WITHOUT_PERSON: Name = Name::new("seatendpoint.answered_without_person");
    /// The request left and the endpoint answered with nothing to hand on: a refusal of its own (a limit, a login, a
    /// server error) or an empty answer.
    pub const REFUSED_BY_ENDPOINT: Name = Name::new("seatendpoint.refused_by_endpoint");
    /// The request left and its end is not known (a timeout, an answer cut after the send): the seat does not send
    /// it again.
    pub const END_NOT_KNOWN: Name = Name::new("seatendpoint.end_not_known");
    /// The request bytes do not read as the port's form.
    pub const UNREADABLE: Name = Name::new("seatendpoint.unreadable");
    /// The agent's definition names another seat.
    pub const NOT_THIS_SEAT: Name = Name::new("seatendpoint.not_this_seat");
    /// The definition is off or retired.
    pub const AGENT_OFF: Name = Name::new("seatendpoint.agent_off");
    /// The definition names no endpoint (its `models` is empty).
    pub const NO_ENDPOINT_NAMED: Name = Name::new("seatendpoint.no_endpoint_named");
    /// The slug the definition names is no offer bound to the role [`crate::ROLE`] here: nothing was sent.
    pub const SLUG_NOT_BOUND: Name = Name::new("seatendpoint.slug_not_bound");
    /// The attempt was done before and its answer is not at hand (it is not kept): nothing is sent again.
    pub const ANSWER_NOT_AT_HAND: Name = Name::new("seatendpoint.answer_not_at_hand");
    /// A call of the try was held for an ask: the entry ends refused, so the held call and its ask are dropped and
    /// nothing is sent.
    pub const CALL_HELD_FOR_AN_ASK: Name = Name::new("seatendpoint.call_held_for_an_ask");
}

pub mod effects {
    use core_pack_api::base::register::Name;
    /// The one effect of a try: one request handed to `model-routing`'s attempt (which reaches its own effects).
    pub const REQUEST_HANDED: Name = Name::new("seatendpoint.request_handed");
}

/// The label of the one stream a try leaves: the endpoint's answer as `model-routing` handed it.
pub const STREAM_ANSWER: Name = Name::new("seatendpoint.answer");

#[cfg(test)]
mod tests;
