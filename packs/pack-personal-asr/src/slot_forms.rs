//! The hub's forms this pack reads and writes (`shared/names/model-routing.md` part 1), from the crates of the forms
//! `model-routing` publishes: a call, an attempt and the offers, and those of its port `model.slot`.
// NAMES[model-routing]

pub use forms_model_call::{
    AttemptAnswered, AttemptAsked, Bind, CallAsked, CallKind, Failure, FailureClass, Finish,
    ImageContent, InputUsage, Locality, Message, OfferAble, OffersAsked, OffersShown, OutputUsage,
    PaidBy, Part, ReasoningKind, Role, SlotAnswer, SpentKind, Terminal, ToolSpec, Usage,
};
pub use forms_model_slot::{
    LoginHandle, ModelHere, ModelLimits, Route, SlotDescribed, SlotRequest,
};

/// The hub's form names for the port `model.slot`.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const SLOT_REQUEST: Name = Name::new("model.form.slot_request");
    pub const SLOT_ANSWER: Name = Name::new("model.form.slot_answer");
    pub const NOTHING: Name = Name::new("model.form.nothing");
    pub const SLOT_DESCRIBED: Name = Name::new("model.form.slot_described");
}
