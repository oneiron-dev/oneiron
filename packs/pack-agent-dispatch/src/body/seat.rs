//! Single private seat hand-over to `dispatch.seat.run`, shared by `dispatch.step` and
//! `dispatch.advance`. No other module in `pack-agent-dispatch` calls `CoreCalls::call_port`.

use super::{decode_exact, encode};
use crate::forms::{SeatEnded, SeatRun};
use crate::ports;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::{CoreCalls, HeldAct, PortAnswer, PortCall};

pub(crate) enum SeatHandover {
    Ended(SeatEnded),
    Held(HeldAct),
    Refused(Refusal),
    // The seat answered, so a reserved try cannot be sent again or treated as refused.
    Undecodable(Refusal),
    Unrecoverable,
}

fn seat_run_call(seat: Name) -> PortCall {
    PortCall::new(ports::SEAT, ports::SEAT_RUN).filled_by(seat)
}

fn decode_answer(answer: PortAnswer) -> SeatHandover {
    match answer {
        PortAnswer::Answered(bytes) => decode_exact(&bytes, "the answer of dispatch.seat.run")
            .map(SeatHandover::Ended)
            .unwrap_or_else(SeatHandover::Undecodable),
        PortAnswer::Held(held) => SeatHandover::Held(held),
        PortAnswer::Refused(refusal) => SeatHandover::Refused(refusal),
        PortAnswer::DoneNotAtHand(_) | PortAnswer::Journalled(_) => SeatHandover::Unrecoverable,
    }
}

/// Hands one try to the named seat filler over `dispatch.seat.run`.
pub(crate) fn run_seat(core: &dyn CoreCalls, seat: Name, request: &SeatRun) -> SeatHandover {
    let call = seat_run_call(seat);
    decode_answer(core.call_port(&call, &encode(request), None))
}

/// Checks whether this act already started a `dispatch.seat.run` fill and reads its Gate outcome
/// without starting a new fill or consuming a slot.
pub(crate) fn prior_seat_outcome(core: &dyn CoreCalls, seat: Name) -> Option<SeatHandover> {
    core.fill_outcome(&seat_run_call(seat)).map(decode_answer)
}
