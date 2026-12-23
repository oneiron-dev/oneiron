//! The forms of `model.offers` and `model.attempt.free.unkept`, from the crate of the forms the pack `model-routing`
//! publishes, and the names of the two verbs. NAMES[model-routing]

use core_pack_api::base::register::Name;

pub use forms_model_call::{
    AttemptAnswered, AttemptAsked, Bind, CallAsked, CallKind, CooldownWhy, Failure, FailureClass,
    Finish, ImageContent, InputUsage, Locality, Message, OfferAble, OffersAsked, OffersShown,
    OutputUsage, PaidBy, Part, PassedOver, ReasoningKind, Role, SlotAnswer, SpentKind, Terminal,
    ToolSpec, Unable, Usage,
};

pub const OFFERS: Name = Name::new("model.offers");
pub const ATTEMPT_FREE_UNKEPT: Name = Name::new("model.attempt.free.unkept");
