//! `compute.rent.up`: one machine for one key. The create leaves after the act, once, and never again.

use super::{Entry, answer, cannot, refused, say, unreadable};
use crate::forms::{About, Create};
use crate::price::{self, Listed};
use crate::{PACK, declaration, guard, ports, wire, words};
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};
use forms_compute::kit::{idem, label};
use forms_compute::names::words as said;
use forms_compute::rent::{RentState, Up, UpOutcome};
use forms_compute::{NetworkEgress, TerminationMode};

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
                    word: words::PROVIDER_REFUSED,
                },
            };
            return say(&state);
        }
        // The row of a request would keep a live link: none is taken before the host places it from a handle.
        if !ask.link.is_empty() {
            return refused(said::UNSUPPORTED);
        }
        let Some(image) = self.boot_image() else {
            return refused(words::NO_BOOT_IMAGE);
        };
        let one = match self.still_offered(&ask, &image) {
            Ok(one) => one,
            Err(word) => return refused(word),
        };
        if guard::on_trial(&bound.row.sku_policy, &ask.offer.funding) && !guard::trial_pays(&one) {
            return refused(words::SKU_NOT_COVERED);
        }
        if let Some(word) = self.standing(&bound)?.flags.first() {
            return refused(word.clone());
        }
        let name = label::key_label(&ask.create_key);
        let there = wire::one(&bound.row.project, &one.zone, "instances", &name);
        match self.get(bound.with_login(there))?.status {
            404 => {}
            // One of this name stands and no row here knows it: made by nobody we can name, so it is not taken up.
            200 => return refused(words::NOT_ITS_OWN),
            _ => return Err(unreadable("the machine of this name")),
        }
        let create = wire::create(&wire::Create {
            project: &bound.row.project,
            name: &name,
            vault_tag: &tag,
            listed: &one,
            image: &image,
            run_seconds: ask.spec.ext.run_ms / 1_000,
            create_key: &ask.create_key,
        });
        let about = (about, ask.offer.expires.min(ask.offer.latest_accept));
        let request = bound.with_login(create);
        let batch = self.send(ports::CREATE, request, ask.create_key, about)?;
        answer(&RentState::Requested, batch)
    }

    /// The class of this exact offer as it is listed now, or why the offer makes no machine: it is not one of this
    /// pack's, its time is over, or the Owner's price list says something else by now.
    fn still_offered(&self, ask: &Up, image: &str) -> Result<Listed, Name> {
        let (offer, ext, now) = (&ask.offer, &ask.spec.ext, self.cx.at);
        let ours = offer.provider == PACK
            && offer.provider_pin == idem::provider_pin(&declaration().pin())
            && offer.image == image
            && (offer.account, offer.workspace, offer.project)
                == (ask.ctx.account, ask.ctx.workspace, ask.ctx.project)
            && offer.isolation == guard::ISOLATION
            && ext.isolation_tier == guard::ISOLATION
            && offer.egress == NetworkEgress::Direct
            && ext.network_egress == NetworkEgress::Direct
            && offer.termination == TerminationMode::ProviderHardEnd { run_ms: ext.run_ms }
            && guard::runs(ext.run_ms);
        let same = |one: &Listed| (&one.class, &one.region) == (&offer.class, &offer.region);
        let one = self.listed().into_iter().find(same).filter(|_| ours);
        let priced = |one: &Listed| {
            let now = price::facts(one, &offer.unit, ext.run_ms);
            now.is_some_and(|now| now == (offer.facts.clone(), offer.maximum))
        };
        let one = one.filter(priced).ok_or(said::OFFER_CHANGED)?;
        if now >= offer.expires || now >= offer.latest_accept {
            return Err(said::OFFER_EXPIRED);
        }
        Ok(one)
    }
}
