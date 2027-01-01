//! `compute.rent.up`: one machine for one key. The create leaves after the act, once, and never again.

use super::{Entry, answer, cannot, refused, say};
use crate::forms::{About, Create};
use crate::price::{self, Class, Size};
use crate::{PACK, declaration, guard, ports, wire, words};
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};
use forms_compute::NetworkEgress;
use forms_compute::kit::{idem, label};
use forms_compute::names::words as said;
use forms_compute::rent::{RentState, Up, UpOutcome};

impl Entry<'_> {
    pub(super) fn up(&self, ask: Up) -> Result<Answer, Refusal> {
        let (bound, tag) = self.bound(&ask.ctx)?;
        if ask.create_key != idem::create_key(&ask.effect) {
            let why = "the key of the create does not follow from its effect";
            return Err(Refusal::new(words::WRONG_KEYS, why));
        }
        let about = About::Create(Box::new(Create {
            ctx: ask.ctx.clone(),
            create_key: ask.create_key,
            effect: ask.effect,
            offer_digest: idem::offer_digest(&ask.offer),
        }));
        // A create of this key left, or is about to: what is known of it, and never a second one.
        if let Some((_, row)) = self.request(&ask.create_key) {
            if row.about != about {
                let why = "a create of this key stands for another offer or enrolment";
                return Err(Refusal::new(words::WRONG_KEYS, why));
            }
            let state = match row.told {
                // It should not leave any more, and nobody can say that it did not.
                None if self.cx.at >= row.not_after => cannot(said::IN_DOUBT),
                None | Some(UpOutcome::Sent) => RentState::Requested,
                Some(UpOutcome::NotConfirmed) => cannot(said::NOT_CONFIRMED),
                Some(UpOutcome::DefinitelyUnsent) => RentState::NeverCreated,
                Some(UpOutcome::RejectedFinal) => RentState::Refused {
                    word: said::DENIED_BY_PROVIDER,
                },
            };
            return say(&state);
        }
        // Nothing of ours reads a pairing link there, and the row of a request would keep it.
        if !ask.link.is_empty() || guard::is_cash(&ask.offer.funding) {
            return refused(said::UNSUPPORTED);
        }
        let template = self.template();
        let (class, size) = match self.still_offered(&ask, &template) {
            Ok(one) => one,
            Err(word) => return refused(word),
        };
        // The wallet and the instances as they are now: what the quote saw may have changed.
        let standing = self.standing(&bound)?;
        if let Some(word) = standing.flags.first() {
            return refused(word.clone());
        }
        let room = standing.fits(&size);
        if let Err((word, ..)) = room.and_then(|()| standing.covers(ask.offer.maximum)) {
            return refused(word);
        }
        let name = label::key_label(&ask.create_key);
        // One of this name stands and no row here knows it: nobody can say who made it, so it is not taken up.
        let mut all = standing.listed.items.iter();
        if all.any(|one| one.claims(&name)) {
            return refused(words::NOT_ITS_OWN);
        }
        let create = wire::create(&wire::Create {
            name: &name,
            vault_tag: &tag,
            class,
            size,
            template: &template,
            idle_seconds: guard::IDLE_SECONDS,
            delete_seconds: guard::DELETE_SECONDS,
        });
        let about = (about, ask.offer.expires.min(ask.offer.latest_accept));
        let request = bound.with_login(create);
        let batch = self.send(ports::CREATE, request, ask.create_key, about)?;
        answer(&RentState::Requested, batch)
    }

    /// The type and the size of this exact offer, or why it makes nothing: it is not one of this pack's, its time is over,
    /// or the rates are others by now.
    fn still_offered(&self, ask: &Up, template: &str) -> Result<(Class, Size), Name> {
        let (offer, ext, now) = (&ask.offer, &ask.spec.ext, self.cx.at);
        let ours = offer.provider == PACK
            && offer.provider_pin == idem::provider_pin(&declaration().pin())
            && offer.image == template
            && (offer.account, offer.workspace, offer.project)
                == (ask.ctx.account, ask.ctx.workspace, ask.ctx.project)
            && offer.region == wire::REGION
            && offer.isolation == guard::ISOLATION
            && ext.isolation_tier == guard::ISOLATION
            && offer.egress == NetworkEgress::Direct
            && ext.network_egress == NetworkEgress::Direct
            && offer.termination == guard::TERMINATION
            && guard::RUN_MS.contains(&ext.run_ms);
        let class = Class::of(&offer.class).filter(|_| ours);
        let class = class.ok_or(said::OFFER_CHANGED)?;
        let size = Size::of(&ask.spec);
        let priced = price::facts(&size, class, &offer.unit, guard::stands(ext.run_ms));
        if priced != Some((offer.facts.clone(), offer.maximum)) {
            return Err(said::OFFER_CHANGED);
        }
        if now >= offer.expires || now >= offer.latest_accept {
            return Err(said::OFFER_EXPIRED);
        }
        Ok((class, size))
    }
}
