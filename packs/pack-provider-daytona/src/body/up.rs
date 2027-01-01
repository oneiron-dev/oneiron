//! `compute.rent.up`: one box for one key. The create leaves after the act, once, and never again.

use super::quote::{egress_held, no_room, size_offered, snapshot};
use super::{Entry, answer, unreadable};
use crate::forms::About;
use crate::price::{self, Size};
use crate::wire::{self, Create};
use crate::{PACK, guard, ports, words};
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::Batch;
use forms_compute::NetworkEgress;
use forms_compute::kit::{idem, label};
use forms_compute::names::words as said;
use forms_compute::rent::{RentState, Up, UpOutcome};

/// What of an offer goes into its create.
struct Checked {
    size: Size,
    stop_minutes: u64,
    snapshot: &'static str,
}

impl Entry<'_> {
    pub(super) fn up(&self, ask: Up) -> Result<Answer, Refusal> {
        let bound = self.bound(&ask.ctx)?;
        if ask.create_key != idem::create_key(&ask.effect) {
            let why = "the key of the create does not follow from its effect";
            return Err(Refusal::new(words::WRONG_KEYS, why));
        }
        // A create of this key left, or is about to: what is known of it, and never a second one.
        if let Some((_, row)) = self.request(&ask.create_key) {
            if row.about.account() != ask.ctx.account {
                let why = "the create of this key left under another account";
                return Err(Refusal::new(words::WRONG_ACCOUNT, why));
            }
            let state = match row.told {
                None | Some(UpOutcome::Sent) => RentState::Requested,
                Some(UpOutcome::NotConfirmed) => RentState::CannotTell {
                    word: said::NOT_CONFIRMED,
                },
                Some(UpOutcome::DefinitelyUnsent | UpOutcome::RejectedFinal) => {
                    RentState::NeverCreated
                }
            };
            return answer(&state, Batch::new());
        }
        let refused = |word: Name| answer(&RentState::Refused { word }, Batch::new());
        let checked = match self.checked(&ask) {
            Ok(checked) => checked,
            Err(word) => return refused(word),
        };
        // Daytona refuses a create over its limits with a status this pack is not told: so they are read first.
        let regions = match self.room(&bound)? {
            Ok(regions) => regions,
            Err(word) => return refused(word),
        };
        let offer = &ask.offer;
        let here =
            |one: &&wire::RegionLimits| (&one.region, &one.class) == (&offer.region, &offer.class);
        let Some(region) = regions.iter().find(here) else {
            return refused(said::OFFER_CHANGED);
        };
        if let Some(why) = no_room(checked.size, region) {
            return refused(why.word);
        }
        let name = label::key_label(&ask.create_key);
        // One of this name stands and no row here knows it: made by nobody we can name, so it is not taken up.
        match self.read(&bound, wire::one_box(&name))?.status {
            404 => {}
            200..=299 => return refused(words::NOT_ITS_OWN),
            _ => return Err(unreadable("Daytona's box")),
        }
        let request = wire::create(&Create {
            name: &name,
            tag: &bound.tag,
            snapshot: checked.snapshot,
            region: &offer.region,
            size: checked.size,
            stop_minutes: checked.stop_minutes,
            offline: offer.egress == NetworkEgress::None,
        });
        let about = About::Create {
            offer_digest: idem::offer_digest(offer),
            ctx: ask.ctx,
            create_key: ask.create_key,
            effect: ask.effect,
        };
        let request = bound.with_login(request);
        let batch = self.send(ports::CREATE, request, ask.create_key, about, None)?;
        answer(&RentState::Requested, batch)
    }

    /// What this exact offer makes, or why it makes nothing: it is not one of this pack's, its box would not end by
    /// itself, its time is over, or its maximum is not what its own size comes to.
    fn checked(&self, ask: &Up) -> Result<Checked, Name> {
        let (offer, ext, now) = (&ask.offer, &ask.spec.ext, self.cx.at);
        let stop_minutes = guard::stop_minutes(&offer.termination).ok_or(words::NO_IDLE_STOP)?;
        let size = size_offered(offer).ok_or(said::OFFER_CHANGED)?;
        let snapshot = snapshot(&offer.image).ok_or(said::OFFER_CHANGED)?;
        let facts = price::facts(size, ext.run_ms, offer.facts.tariff_as_of);
        let ours = offer.provider == PACK
            && (offer.account, offer.workspace, offer.project)
                == (ask.ctx.account, ask.ctx.workspace, ask.ctx.project)
            && offer.isolation == guard::ISOLATION
            && ext.isolation_tier == guard::ISOLATION
            && offer.egress == ext.network_egress
            && egress_held(&offer.egress)
            && offer.termination == guard::TERMINATION
            && offer.image == ext.image
            && ext.volume_mounts.is_empty()
            && facts.as_ref() == Some(&offer.facts)
            && price::maximum(&offer.facts) == Some(offer.maximum)
            && ask.link.is_empty();
        if !ours {
            return Err(said::OFFER_CHANGED);
        }
        if now >= offer.expires || now >= offer.latest_accept {
            return Err(said::OFFER_EXPIRED);
        }
        Ok(Checked {
            size,
            stop_minutes,
            snapshot,
        })
    }
}
