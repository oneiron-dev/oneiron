// PORTED FROM crates/oneiron/src/surface_event/inbound.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/surface_event/comm_intake.rs @ fc850abbb26
//! The checks of one event that came in, before anything is read or written. Values in, a verdict out.

use crate::forms::EventIn;

/// The most bytes of the platform's own id of an event, of a conversation and of an address. A ceiling that
/// keeps a row small, set high: no policy.
pub const MAX_OUTSIDE_ID_BYTES: usize = 1024;

/// Why an event is refused before it lands. Each has one word a receipt can end in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventFault {
    /// The platform's own id of the event is empty or blank.
    NoEventId,
    /// The conversation's id is empty or blank.
    NoThread,
    /// The sender's address is empty or blank.
    NoSender,
    /// A reaction, a tap or a finished card that names no message it is about.
    NoTarget,
    /// A reaction with no mark.
    NoMark,
    /// An id or an address over [`MAX_OUTSIDE_ID_BYTES`], or one with a control character.
    NotAnId,
}

impl EventFault {
    /// The word of the fault, for a refusal's text.
    /// Old `surface_event/inbound.rs`, `InboundSurfaceRejectionReason::as_str` for the faults of the input.
    pub fn word(self) -> &'static str {
        todo!("port of old surface_event/inbound.rs, the rejection reasons of an input")
    }
}

/// The checks of one event: it names its own id, its conversation and its sender; a reaction names its mark and
/// its message; a tap and a finished card name their message. Its words are never checked here: what comes in is
/// the contact's turn and carries nobody's authority.
/// Old `surface_event/inbound.rs`, `InboundSurfaceEventInput::validate` and the checks of
/// `route_inbound_surface_event_admitting_in_txn`; `comm_intake.rs` for the sender's address.
pub fn check_event(event: &EventIn) -> Result<(), EventFault> {
    let _ = event;
    todo!("port of old surface_event/inbound.rs, InboundSurfaceEventInput::validate")
}

/// The address of a sender in the one form two events of one sender share: trimmed, and compared as the old code
/// compares a counterparty's key.
/// Old `surface_event/inbound.rs`, `SurfaceCounterpartyStamp::reference_key`; `comm_intake.rs`.
pub fn sender_key(address: &str) -> String {
    let _ = address;
    todo!("port of old surface_event/inbound.rs, SurfaceCounterpartyStamp::reference_key")
}
