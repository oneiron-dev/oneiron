//! The forms this pack reads and writes. Its own (the answer of `seatendpoint.describe`), and the path here to those of
//! the packs it meets. Those are written once, each in the crate of its port: the port `dispatch.seat`
//! (`forms-dispatch`), a definition and what a run was started with (`forms-agentdef`), the offers and an attempt
//! (`forms-model-call`). `persona`'s kit has no such crate yet: it is spelt again below, field for field (postcard: fields
//! in this order, variants numbered from 0 in this order), and a test compares it with that pack's own byte for byte.

use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

pub use forms_agentdef::{
    Bound, Definition, DefinitionSeen, DialValue, GetArgs, IN_CONTEXT, ResolveInput, Resolved,
    ResolvedInContext, SeatOf, SeatOfArgs, SkillRef, VersionRef,
};

pub use forms_dispatch::{
    Cause, ChildStart, MessageClass, Narrowing, RunRef, SeatDescribed, SeatEnd, SeatEnded,
    SeatNote, SeatNoted, SeatRun, StreamLeft, WakeCarried,
};

pub use forms_model_call::{
    AttemptAnswered, AttemptAsked, Bind, CallAsked, CallKind, CooldownWhy, Failure, FailureClass,
    Finish, ImageContent, InputUsage, Locality, Message, OfferAble, OffersAsked, OffersShown,
    OutputUsage, PaidBy, Part, PassedOver, ReasoningKind, Role, SlotAnswer, SpentKind, Terminal,
    ToolSpec, Unable, Usage,
};

pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("seatendpoint.form.nothing");
    pub const ENDPOINTS_SEEN: Name = Name::new("seatendpoint.form.endpoints_seen");
    // NAMES[agent-dispatch]: the forms of the port `dispatch.seat`.
    pub const SEAT_NOTHING: Name = Name::new("dispatch.form.seat_nothing");
    pub const SEAT_DESCRIBED: Name = Name::new("dispatch.form.seat_described");
    pub const SEAT_RUN: Name = Name::new("dispatch.form.seat_run");
    pub const SEAT_ENDED: Name = Name::new("dispatch.form.seat_ended");
    pub const SEAT_NOTE: Name = Name::new("dispatch.form.seat_note");
    pub const SEAT_NOTED: Name = Name::new("dispatch.form.seat_noted");
}

// ---- this pack's own ----

/// The answer of `seatendpoint.describe`: the offers bound to the role `seat_endpoint` at the call's place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EndpointsSeen {
    pub endpoints: Vec<EndpointSeen>,
}

/// One endpoint: its slug (the offer's name), its provider when `model-routing` names it, whether a try may go there
/// now, and when not, `model-routing`'s reason as it gave it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EndpointSeen {
    pub slug: String,
    pub provider: Option<String>,
    pub ready: bool,
    pub why_not: Option<Unable>,
}

// ---- persona: `persona.kit.compile` (NAMES[persona]), field for field as that pack publishes it ----

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LeavesTo {
    Home,
    OwnMachines,
    Hosted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitCompileArgs {
    pub person: Id,
    pub situation: String,
    pub room_tokens: u32,
    pub reader: String,
    pub leaves_to: LeavesTo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KitSection {
    Persona,
    Ruling,
    Case,
    Exchange,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitPart {
    pub section: KitSection,
    pub row: RowKey,
    pub version: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitCut {
    pub section: KitSection,
    pub row: RowKey,
    pub why: Name,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kit {
    pub text: String,
    pub kit: Id,
    pub parts: Vec<KitPart>,
    pub cut: Vec<KitCut>,
}

/// Every form the declaration names, once each.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<()>(names::NOTHING);
    w.form::<EndpointsSeen>(names::ENDPOINTS_SEEN);
    w.form::<()>(names::SEAT_NOTHING);
    w.form::<SeatDescribed>(names::SEAT_DESCRIBED);
    w.form::<SeatRun>(names::SEAT_RUN);
    w.form::<SeatEnded>(names::SEAT_ENDED);
    w.form::<SeatNote>(names::SEAT_NOTE);
    w.form::<SeatNoted>(names::SEAT_NOTED);
}

#[cfg(test)]
mod tests {
    #[test]
    fn seat_endpoint_form_walker_covers_every_declared_verb() {
        let mut probe = core_pack_api::FormNames::default();
        crate::forms(&mut probe);
        probe.against(&crate::declaration()).unwrap();
    }
}
