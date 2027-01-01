//! `compute.rent.up`: one machine for one key. The create leaves after the act, once, and never again.

use super::{Entry, answer, cannot, refused, say, unreadable};
use crate::forms::{About, Create};
use crate::price::{self, Listed};
use crate::{PACK, guard, ports, wire, words};
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};
use forms_compute::kit::{idem, label};
use forms_compute::names::words as said;
use forms_compute::rent::{RentState, Up, UpOutcome};
use forms_compute::NetworkEgress;

/// The longest pairing link, in bytes.
const LINK_MAX: usize = 4_096;

impl Entry<'_> {
    pub(super) fn up(&self, ask: Up) -> Result<Answer, Refusal> {
        let (bound, tag) = self.bound(&ask.ctx)?;
        if ask.create_key != idem::create_key(&ask.effect) {
            let why = "the key of the create does not follow from its effect";
            return Err(Refusal::new(words::WRONG_KEYS, why));
        }
        // A create of this key left, or is about to: what is known of it, and never a second one.
        if let Some((_, row)) = self.request(&ask.create_key) {
            let state = match row.told {
                None | Some(UpOutcome::Sent) => RentState::Requested,
                Some(UpOutcome::NotConfirmed) => cannot(said::NOT_CONFIRMED),
                Some(UpOutcome::DefinitelyUnsent) => RentState::NeverCreated,
                Some(UpOutcome::RejectedFinal) => RentState::Refused {
                    word: said::DENIED_BY_PROVIDER,
                },
            };
            return say(&state);
        }
        let one = match self.still_offered(&ask, &bound.row.region) {
            Ok(one) => one,
            Err(word) => return refused(word),
        };
        let Some(image) = self.boot_image() else {
            return refused(words::NO_BOOT_IMAGE);
        };
        if ask.link.len() > LINK_MAX {
            return Err(unreadable("the pairing link"));
        }
        if let Some(word) = self.standing(&bound)?.flags.first() {
            return refused(word.clone());
        }
        let name = label::key_label(&ask.create_key);
        let region = &bound.row.region;
        // One under this key stands and no row here knows it: nobody can say who made it, so it is not taken up.
        let there = self.instances(&bound, wire::instances_of(region, &name))?;
        if !there.items.is_empty() {
            return refused(words::NOT_ITS_OWN);
        }
        let create = wire::run(&wire::Run {
            listed: &one,
            image: &image,
            lease: &name,
            vault_tag: &tag,
            create_key: &ask.create_key,
            link: &ask.link,
        });
        let about = Create {
            ctx: ask.ctx.clone(),
            create_key: ask.create_key,
            effect: ask.effect,
            offer_digest: idem::offer_digest(&ask.offer),
        };
        let about = About::Create(Box::new(about));
        let request = bound.with_login(create);
        let batch = self.send(ports::CREATE, request, ask.create_key, about)?;
        answer(&RentState::Requested, batch)
    }

    /// The class of this exact offer as it is listed now, or why the offer makes no machine: it is not one of this
    /// pack's, its time is over, or the Owner's price list says something else by now.
    fn still_offered(&self, ask: &Up, region: &str) -> Result<Listed, Name> {
        let (offer, ext, now) = (&ask.offer, &ask.spec.ext, self.cx.at);
        let ours = offer.provider == PACK
            && (offer.account, offer.workspace, offer.project)
                == (ask.ctx.account, ask.ctx.workspace, ask.ctx.project)
            && offer.isolation == guard::ISOLATION
            && ext.isolation_tier == guard::ISOLATION
            && offer.egress == NetworkEgress::Direct
            && ext.network_egress == NetworkEgress::Direct
            && offer.termination == guard::TERMINATION
            && offer.region == region
            && guard::RUN_MS.contains(&ext.run_ms);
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
