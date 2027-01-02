//! The **model routing** pack: which offer serves a call to a model.
//!
//! The one decision it hides: the binding of a role to offers (an offer is a model at a place), the order they are
//! tried in, and when one rests. The protocol, the weights, the hold on a line, the key and the check of a route are
//! not its own: a filler of the port [`port::SLOT`] speaks to a model, and the core judges every act.
//!
//! A host adds the pack with two calls: [`declaration`] (data) and [`body`] (the compiled body).
//!
//! Where to look: [`kinds`], [`verbs`], [`keys`], [`port`] and [`words`] are every name the pack declares;
//! `forms.rs` is every form other packs read (the port's first); `declaration.rs` the declaration item by item;
//! `body/` the verbs; the other modules are pure rules, values in and values out.

mod body;
mod declaration;
pub mod forms;

pub mod cache_usage;
pub mod cache_warmth;
pub mod call_deadline;
#[path = "../../continuation.rs"]
pub mod continuation;
pub mod cooldown;
pub mod job_offer;
pub mod model_facts;
pub mod model_pack;
pub mod quote;
pub mod role_binding;
pub mod schema_fit;

#[cfg(test)]
#[path = "../../test_slot.rs"]
pub mod test_slot;
#[cfg(test)]
mod tests;

pub use body::ModelBody;
pub use declaration::{VERSION, declaration};

/// Every form this pack's declaration names, once each, with its Rust type (the FormWalker seam): [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("model");

/// The compiled body of the pack.
pub fn body() -> ModelBody {
    ModelBody::new()
}

/// Its kinds of row. Each is a table of the pack's own and holds no content of people.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A provider: the pack that fills the port for it, the kept login it uses, its limits, the codec of each kind.
    pub const PROVIDER: Name = Name::new("model.provider");
    /// A model's facts: what it takes and gives, its prices, its descriptions, its scores, the day it retires.
    pub const MODEL: Name = Name::new("model.model");
    /// An offer: a model at a provider, the provider's own name for it, the kinds of call, how it is paid.
    pub const OFFER: Name = Name::new("model.offer");
    /// What a filler serves on one machine now. "On this machine" is derived from it.
    pub const HERE: Name = Name::new("model.here");
    /// A named set: for each role an ordered list of offers.
    pub const SEASON: Name = Name::new("model.season");
    /// An offer resting on one machine: until when, why, how many strikes.
    pub const COOLDOWN: Name = Name::new("model.cooldown");
    /// The turn of the fills at one place: one row a place, keyed by the place's encoding, which holds the act that
    /// last put it. A fill is bound to it ONLY where the call named it (`ActInput::binds`: a caller that is held
    /// first); every verb that changes a row a request is made from puts it again. Every other fill is bound to
    /// its offer's row.
    pub const FILL: Name = Name::new("model.fill");
    /// The heals of one model's replies at one place: how many replies a caller's loop healed, the repairs they took
    /// and the moment of the last. One row a model and place, keyed by the model's id and the place; written by
    /// `model.heal.report` alone and removed with its model's row. It holds counts and a moment, never a word of a
    /// reply.
    pub const HEAL: Name = Name::new("model.heal");
}

/// Its verbs. The power a caller needs is the verb's own name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Read: the offers that can serve a role here for this caller, and for each that cannot, why; then each able
    /// offer's route and its model's context room ([`crate::forms::OffersWithContexts`]).
    pub const OFFERS: Name = Name::new("model.offers");
    /// The binding of one walk, made ONCE for its act: the same question and answer as [`OFFERS`], as a write whose
    /// answer the Gate keeps. A walk calls it first, so a walk that runs again tries the offers of its first run.
    pub const BIND: Name = Name::new("model.bind");
    /// One typed question: task and model descriptions in, one model and its effort out, and where it was answered.
    pub const CHOOSE: Name = Name::new("model.choose");
    /// The kinds of call: bind, then walk. Input [`crate::forms::CallAsked`], output
    /// [`crate::forms::CallAnsweredWithHost`]: a [`crate::forms::CallAnswered`], then where the call ran.
    pub const GENERATE: Name = Name::new("model.generate");
    /// `model.generate` whose answer the Gate does not keep.
    pub const GENERATE_UNKEPT: Name = Name::new("model.generate.unkept");
    pub const EMBED: Name = Name::new("model.embed");
    pub const RERANK: Name = Name::new("model.rerank");
    pub const TAG: Name = Name::new("model.tag");
    pub const SCORE: Name = Name::new("model.score");
    pub const TRANSCRIBE: Name = Name::new("model.transcribe");
    pub const SPEAK: Name = Name::new("model.speak");
    /// `model.transcribe` and `model.speak` whose answer the Gate does not keep: the heard words and the clip of a
    /// person are kept by no receipt. Same forms as their kept twins, same rule as [`GENERATE_UNKEPT`].
    pub const TRANSCRIBE_UNKEPT: Name = Name::new("model.transcribe.unkept");
    pub const SPEAK_UNKEPT: Name = Name::new("model.speak.unkept");
    /// The kinds of call off the record: each walks with the unkept attempt verbs, so only a filler that said of
    /// its own entry that the Gate keeps no answer of it is asked.
    pub const UNKEPT_CALLS: [Name; 3] = [GENERATE_UNKEPT, TRANSCRIBE_UNKEPT, SPEAK_UNKEPT];
    pub const IMAGE: Name = Name::new("model.image");
    /// One attempt at one offer that is free or paid by a plan.
    pub const ATTEMPT_FREE: Name = Name::new("model.attempt.free");
    /// One attempt at one offer paid by use: money leaves, held on the payer's line before the request.
    pub const ATTEMPT_PAID: Name = Name::new("model.attempt.paid");
    /// The twins of the two attempt verbs whose answer the Gate does not keep: `model.generate.unkept` walks with them.
    pub const ATTEMPT_FREE_UNKEPT: Name = Name::new("model.attempt.free.unkept");
    pub const ATTEMPT_PAID_UNKEPT: Name = Name::new("model.attempt.paid.unkept");
    /// The four attempt verbs.
    pub const ATTEMPTS: [Name; 4] = [ATTEMPT_FREE, ATTEMPT_PAID, ATTEMPT_FREE_UNKEPT, ATTEMPT_PAID_UNKEPT];
    pub const PROVIDER_PUT: Name = Name::new("model.provider.put");
    pub const PROVIDER_REMOVE: Name = Name::new("model.provider.remove");
    pub const MODEL_PUT: Name = Name::new("model.model.put");
    pub const MODEL_REMOVE: Name = Name::new("model.model.remove");
    pub const OFFER_PUT: Name = Name::new("model.offer.put");
    pub const OFFER_REMOVE: Name = Name::new("model.offer.remove");
    pub const SEASON_PUT: Name = Name::new("model.season.put");
    pub const SEASON_REMOVE: Name = Name::new("model.season.remove");
    /// An Owner puts a resting offer back.
    pub const COOLDOWN_CLEAR: Name = Name::new("model.cooldown.clear");
    /// The job that asks each filler what it serves on this machine; also a verb.
    pub const HERE_REPORT: Name = Name::new("model.here.report");
    /// A caller's loop says that it healed one reply of a model (a wrapping fence stripped, a made-up block thrown
    /// away): input [`crate::forms::HealReport`], output [`crate::forms::HealCount`] (the count after it). The one
    /// writer of `model.heal`.
    pub const HEAL_REPORT: Name = Name::new("model.heal.report");
    /// Read: the heal count of one model at the caller's place. Input [`crate::forms::Named`] (the model's id),
    /// output [`crate::forms::HealCount`].
    pub const HEAL_COUNT: Name = Name::new("model.heal.count");
    /// Port filler for `model.catalogue.for_lead`. Only the core calls it.
    pub const CATALOGUE_FOR_LEAD: Name = Name::new("model.catalogue.for_lead");

    /// The eight kinds of call and the three unkept twins, each with the kind it asks a filler for.
    pub const CALLS: [(Name, crate::forms::CallKind); 11] = {
        use crate::forms::CallKind::*;
        [(GENERATE, Generate), (GENERATE_UNKEPT, Generate), (EMBED, Embed), (RERANK, Rerank), (TAG, Tag), (SCORE, Score), (TRANSCRIBE, Transcribe), (TRANSCRIBE_UNKEPT, Transcribe), (SPEAK, Speak), (SPEAK_UNKEPT, Speak), (IMAGE, Image)]
    };
}

/// The slot's inside operations. Packs fill `serve` and `describe`; the host alone fills `continue`.
pub mod port {
    use core_pack_api::base::register::Name;
    pub const SLOT: Name = Name::new("model.slot");
    /// One call to a model: request [`crate::forms::SlotRequest`], answer [`crate::forms::SlotAnswer`].
    pub const SERVE: Name = Name::new("model.slot.serve");
    /// What the filler serves on this machine: request `()`, answer [`crate::forms::SlotDescribed`].
    pub const DESCRIBE: Name = Name::new("model.slot.describe");
    /// Continue text from a file supplied by value. Only the host fills this operation.
    pub const CONTINUE: Name = Name::new("model.slot.continue");
    /// The catalogue port, offered and filled by this pack.
    pub const CATALOGUE: Name = Name::new("model.catalogue");
    /// Role list, lead models, and place-cut catalogue rows for one lead and standing Grant.
    pub const CATALOGUE_FOR_LEAD: Name = Name::new("model.catalogue.for_lead");
}

/// Its Setting keys. Every key is NORMAL.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Role to an ordered list of offers; the narrowest place wins.
    pub const ROLES: Name = Name::new("model.roles");
    /// Purpose to role.
    pub const PURPOSES: Name = Name::new("model.purposes");
    /// An agent's own list of models; empty narrows nothing.
    pub const AGENT_MODELS: Name = Name::new("model.agent.models");
    /// The season in force.
    pub const SEASON: Name = Name::new("model.season");
    /// Moves local offers to the front and hides none.
    pub const PREFER_LOCAL: Name = Name::new("model.prefer_local");
    /// The roles kept on this machine, by name; empty (the default) keeps none. A call of a role in the list goes to
    /// offers whose provider names no host and to no other: where none of those serves, it ends
    /// `model.failure.route_refused` and nothing leaves ([`crate::role_binding::kept_here`]).
    // CHOICE[local-only-name]: the row gives this key no name. This spelling stands in until one is ruled: it is
    // written here and in the pack's `NOTES.md` and `PACK.md`, and nowhere else (code and tests use the constant).
    pub const LOCAL_ONLY: Name = Name::new("model.roles.local_only");
    /// Third-party cloud offers or providers permitted at this place, by exact offer or provider
    /// name. Absent imposes no third-party restriction; `[]` keeps calls local (`OnDevice` and
    /// `OwnServer`) and refuses `ThirdParty` offers with `model.failure.route_refused`; a
    /// non-empty list admits only matching third-party offers alongside local ones
    /// ([`crate::role_binding::apply_cloud_allowlist`]). Never weakens [`LOCAL_ONLY`] or
    /// `Bind::OnDevice`.
    pub const CLOUD_ALLOWLIST: Name = Name::new("model.cloud_allowlist");
    pub const COOLDOWN_FIRST_SECS: Name = Name::new("model.cooldown.first_secs");
    pub const COOLDOWN_GROWTH: Name = Name::new("model.cooldown.growth");
    pub const COOLDOWN_LONGEST_SECS: Name = Name::new("model.cooldown.longest_secs");
    pub const HEALTH_REST_FIRST_SECS: Name = Name::new("model.health.rest_first_secs");
    pub const HEALTH_REST_LONGEST_SECS: Name = Name::new("model.health.rest_longest_secs");
    pub const HEALTH_STABLE_ANSWERS: Name = Name::new("model.health.stable_answers");
    pub const HEALTH_STABLE_SECS: Name = Name::new("model.health.stable_secs");
    pub const HEALTH_PROBE_HOLD_LONGEST_SECS: Name = Name::new("model.health.probe_hold_longest_secs");
    pub const UNAVAILABLE_RETRY_AFTER_SECS: Name = Name::new("model.unavailable.retry_after_secs");
    pub const SCHEMA_ATTEMPTS: Name = Name::new("model.schema.attempts");
    pub const HERE_EVERY: Name = Name::new("model.here.every");
}

/// The words of its receipts and refusals.
pub mod words {
    use core_pack_api::base::register::Name;
    /// A call was served: the receipt names the offer, the model and those passed over.
    pub const SERVED: Name = Name::new("model.served");
    /// No offer is bound to the role here for this caller.
    pub const NO_OFFER: Name = Name::new("model.no_offer");
    /// Every bound offer rests; the sentence gives the earliest reset.
    pub const ALL_COOLING: Name = Name::new("model.all_cooling");
    /// The payer's line refused the hold and nobody waits on the work.
    pub const UNPAID: Name = Name::new("model.unpaid");
    /// The answer was cut after its first shown part.
    pub const CUT: Name = Name::new("model.cut");
    /// A paid request left and its end is not known: nothing is sent again.
    pub const NOT_CONFIRMED: Name = Name::new("model.not_confirmed");
    /// An attempt names an offer outside the caller's binding.
    pub const OFFER_NOT_BOUND: Name = Name::new("model.offer_not_bound");
    /// An attempt names an offer that rests.
    pub const OFFER_COOLING: Name = Name::new("model.offer_cooling");
    /// An offer paid by use was asked on `model.attempt.free`.
    pub const OFFER_PAID_BY_USE: Name = Name::new("model.offer_paid_by_use");
    /// An offer that is free or paid by a plan was asked on `model.attempt.paid`: no money is held for it.
    pub const OFFER_NOT_PAID_BY_USE: Name = Name::new("model.offer_not_paid_by_use");
    /// The amount held for a paid attempt is below the largest the request can cost at the offer's prices.
    pub const QUOTE_BELOW_COST: Name = Name::new("model.quote_below_cost");
    /// A paid request cannot be sent and answered inside its act yet: the paid attempt verbs refuse with this word
    /// before anything is sent, and the Gate gives the act's hold back. A walk passes an offer paid by use over.
    pub const PAID_NOT_CARRIED: Name = Name::new("model.paid_not_carried");
    /// A catalogue row contradicts itself; the sentence names the field.
    pub const ROW_INVALID: Name = Name::new("model.row_invalid");
    /// A row a verb names is not there, or not shown to this caller.
    pub const NO_SUCH_ROW: Name = Name::new("model.no_such_row");
    /// A value is over a bound of the pack (a name's length, a list's count).
    pub const OVER_BOUND: Name = Name::new("model.over_bound");
    pub const UNREADABLE: Name = Name::new("model.unreadable");
    pub const NO_SUCH_VERB: Name = Name::new("model.no_such_verb");
    /// The reply did not fit its schema after the attempts `model.schema.attempts` allows.
    pub const SCHEMA_NOT_MET: Name = Name::new("model.schema_not_met");
    /// The row an attempt's fill was bound to is gone or was changed (the offer's row, or the place's fill turn,
    /// which every change of a row a request is made from puts again): the fill is not done under the request made
    /// before the change. Nothing was sent; the call may be made again. A walk hands on to its next offer after a
    /// rung that ended so, and ends with this word itself when no offer is left and no request of it failed.
    pub const OFFER_CHANGED: Name = Name::new("model.offer_changed");
    /// An attempt off the record names an offer whose filler has not said that its entry keeps no answer.
    pub const ANSWER_KEPT: Name = Name::new("model.answer_kept");
    /// A call names a voice, and no able offer of the voice's own provider can speak it: nothing was sent to
    /// another provider's offer.
    pub const VOICE_NOT_SERVED: Name = Name::new("model.voice_not_served");
    /// A rung of a walk met an offer that is marked as an outside agent, or its offer was marked while it waited
    /// and what became of its fill is known (its answer is not taken): the walk passes it over.
    pub const OFFER_OUTSIDE_AGENT: Name = Name::new("model.offer_outside_agent");
    /// A heal report names no repair: a reply that took none was not healed.
    pub const NO_REPAIR: Name = Name::new("model.no_repair");

    /// The closed list of failure classes, as words: `model.failure.<class>`.
    pub mod failure {
        use core_pack_api::base::register::Name;
        pub const RATE_LIMITED: Name = Name::new("model.failure.rate_limited");
        pub const QUOTA_SPENT: Name = Name::new("model.failure.quota_spent");
        pub const SERVER_ERROR: Name = Name::new("model.failure.server_error");
        pub const TIMEOUT: Name = Name::new("model.failure.timeout");
        pub const NOT_SENT: Name = Name::new("model.failure.not_sent");
        pub const ROUTE_REFUSED: Name = Name::new("model.failure.route_refused");
        pub const AUTH: Name = Name::new("model.failure.auth");
        pub const SEAT_SIGNED_OUT: Name = Name::new("model.failure.seat_signed_out");
        pub const EMPTY: Name = Name::new("model.failure.empty");
        pub const INVALID_REQUEST: Name = Name::new("model.failure.invalid_request");
        pub const CONTEXT_EXCEEDED: Name = Name::new("model.failure.context_exceeded");
        pub const CONTENT_FILTERED: Name = Name::new("model.failure.content_filtered");
        pub const UNSUPPORTED: Name = Name::new("model.failure.unsupported");
        pub const CUT_AFTER_SEND: Name = Name::new("model.failure.cut_after_send");
    }
}

/// The names of the effects its writes have.
pub mod effects {
    use core_pack_api::base::register::Name;
    /// Rows of the catalogue, of the cooldowns and of the heal counts.
    pub const ROWS: Name = Name::new("model.rows");
    /// The binding of one walk, kept by the Gate with the walk's act: no row of the pack.
    pub const WALK_BOUND: Name = Name::new("model.walk_bound");
    /// A request handed to a filler of the port.
    pub const REQUEST_SENT: Name = Name::new("model.request_sent");
}

/// The unit a paid attempt is quoted in: millionths of a US dollar.
pub const UNIT_MICRO_USD: Name = Name::new("model.unit.micro_usd");
