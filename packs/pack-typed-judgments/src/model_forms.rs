//! The forms of `model-routing` this pack calls (`model.score`, `model.generate`, `model.offers`), from the crate of the
//! forms that pack publishes. Not named, because this pack neither sends nor reads them: `Offer` (a row of the
//! catalogue: `outside_agent` reaches a caller only as `Unable::OutsideAgent`), `AttemptAsked` (with `rung_of_walk` at
//! its end) and `Bound` (the answer of `model.bind`): the walk inside a call sends them, never this pack. Every refusal
//! of a call is a rung's error to this pack, whatever its word (`model.failure.timeout` at a first run past the
//! deadline, `model.not_confirmed` on a run again, `model.offer_outside_agent`): no word is matched. The test
//! `real_hub` calls the real hub.

pub use forms_model_call::{
    Bind, CallAnswered, CallAsked, CallKind, CooldownWhy, Failure, FailureClass, Finish,
    ImageContent, InputUsage, Locality, Message, OfferAble, OffersAsked, OffersShown, OutputUsage,
    PaidBy, Part, PassedOver, ReasoningKind, Role, ServedBy, SpentKind, ToolSpec, Unable, Usage,
};

/// The verbs and their form names.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const SCORE: Name = Name::new("model.score");
    pub const GENERATE: Name = Name::new("model.generate");
    pub const OFFERS: Name = Name::new("model.offers");
    /// The hub's own verbs its walk calls inside a call of this pack (its names, part 2): the pack's Grant names them.
    pub const BIND: Name = Name::new("model.bind");
    pub const ATTEMPT_FREE: Name = Name::new("model.attempt.free");
}

/// The able offers of an answer of `model.offers`. The form is read whole, with the offers passed over; what the hub
/// writes after it (the routes, the context rooms) is left unread. `None`: the answer does not read.
pub fn able_offers(bytes: &[u8]) -> Option<Vec<OfferAble>> {
    let (shown, _) = postcard::take_from_bytes::<OffersShown>(bytes).ok()?;
    Some(shown.able)
}
