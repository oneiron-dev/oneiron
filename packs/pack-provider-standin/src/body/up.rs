//! `compute.rent.up`: one box for one key. The create leaves after the act, once, and never again.

use super::{Entry, answer, unreadable};
use crate::forms::About;
use crate::{PACK, guard, ports, price, wire, words};
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::Batch;
use forms_compute::kit::{idem, label};
use forms_compute::names::words as said;
use forms_compute::rent::{RentState, Up, UpOutcome};
use forms_compute::{NetworkEgress, TerminationMode};

impl Entry<'_> {
    pub(super) fn up(&self, ask: Up) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        if ask.create_key != idem::create_key(&ask.effect) {
            let why = "the key of the create does not follow from its effect";
            return Err(Refusal::new(words::WRONG_KEYS, why));
        }
        // A create of this key left, or is about to: what is known of it, and never a second one.
        if let Some((_, row)) = self.request(&ask.create_key) {
            let state = match row.told {
                None | Some(UpOutcome::Sent) => RentState::Requested,
                Some(UpOutcome::NotConfirmed) => RentState::CannotTell {
                    word: said::NOT_CONFIRMED,
                },
                Some(UpOutcome::DefinitelyUnsent) => RentState::NeverCreated,
                Some(UpOutcome::RejectedFinal) => RentState::Refused {
                    word: words::PROVIDER_REFUSED,
                },
            };
            return answer(&state, Batch::new());
        }
        if let Some(word) = self.refused(&ask) {
            return answer(&RentState::Refused { word }, Batch::new());
        }
        let name = label::key_label(&ask.create_key);
        let far = self.get(bound.with_login(wire::boxes(&name)))?;
        let stands = wire::boxes_seen(&far).ok_or_else(|| unreadable("the service's boxes"))?;
        // One of this name stands and no row here knows it: made by nobody we can name, so it is not taken up.
        if !stands.boxes.is_empty() {
            let word = words::NOT_ITS_OWN;
            return answer(&RentState::Refused { word }, Batch::new());
        }
        let run_ms = ask.spec.ext.run_ms;
        let about = About::Create {
            ctx: ask.ctx,
            create_key: ask.create_key,
            effect: ask.effect,
            offer_digest: idem::offer_digest(&ask.offer),
        };
        let request = bound.with_login(wire::create(&name, &bound.tag, &ask.offer, run_ms));
        let batch = self.send(ports::CREATE, request, ask.create_key, about)?;
        answer(&RentState::Requested, batch)
    }

    /// Why this exact offer makes no box: it is not one of this pack's, its time is over, or its maximum is not what
    /// its own parts come to.
    fn refused(&self, ask: &Up) -> Option<Name> {
        let (offer, ext, now) = (&ask.offer, &ask.spec.ext, self.cx.at);
        let ours = offer.provider == PACK
            && (offer.account, offer.workspace, offer.project)
                == (ask.ctx.account, ask.ctx.workspace, ask.ctx.project)
            && offer.isolation == guard::ISOLATION
            && ext.isolation_tier == guard::ISOLATION
            && offer.egress == NetworkEgress::None
            && ext.network_egress == NetworkEgress::None
            && offer.termination == TerminationMode::ProviderHardEnd { run_ms: ext.run_ms }
            && price::maximum(&offer.facts) == Some(offer.maximum)
            && ask.link.is_empty();
        if !ours {
            return Some(said::OFFER_CHANGED);
        }
        (now >= offer.expires || now >= offer.latest_accept).then_some(said::OFFER_EXPIRED)
    }
}
