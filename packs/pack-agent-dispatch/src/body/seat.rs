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
    Unrecoverable,
}

fn seat_run_call(seat: Name) -> PortCall {
    PortCall::new(ports::SEAT, ports::SEAT_RUN).filled_by(seat)
}

fn decode_answer(answer: PortAnswer) -> Result<SeatHandover, Refusal> {
    match answer {
        PortAnswer::Answered(bytes) => {
            let ended = decode_exact::<SeatEnded>(&bytes, "the answer of dispatch.seat.run")?;
            Ok(SeatHandover::Ended(ended))
        }
        PortAnswer::Held(held) => Ok(SeatHandover::Held(held)),
        PortAnswer::Refused(refusal) => Ok(SeatHandover::Refused(refusal)),
        PortAnswer::DoneNotAtHand(_) | PortAnswer::Journalled(_) => Ok(SeatHandover::Unrecoverable),
    }
}

/// Hands one try to the named seat filler over `dispatch.seat.run`.
pub(crate) fn run_seat(
    core: &dyn CoreCalls,
    seat: Name,
    request: &SeatRun,
) -> Result<SeatHandover, Refusal> {
    let call = seat_run_call(seat);
    decode_answer(core.call_port(&call, &encode(request), None))
}

/// Checks whether this act already started a `dispatch.seat.run` fill and reads its Gate outcome
/// without starting a new fill or consuming a slot.
pub(crate) fn prior_seat_outcome(
    core: &dyn CoreCalls,
    seat: Name,
) -> Result<Option<SeatHandover>, Refusal> {
    let call = seat_run_call(seat);
    match core.fill_outcome(&call) {
        None => Ok(None),
        Some(answer) => decode_answer(answer).map(Some),
    }
}
