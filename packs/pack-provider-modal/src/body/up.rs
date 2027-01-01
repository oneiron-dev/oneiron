//! `compute.rent.up`: one box for one key. The create leaves after the act, once, and never again.

use super::quote::{class, growth, never, offer, sizes};
use super::{Entry, answer, unreadable};
use crate::forms::About;
use crate::price::{self, Size, Tariff};
use crate::wire::{self, Create};
use crate::{guard, ports, words};
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::Batch;
use forms_compute::NetworkEgress;
use forms_compute::kit::idem;
use forms_compute::names::words as said;
use forms_compute::rent::{ComputeOffer, RentState, Up, UpOutcome};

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
        let (ext, now) = (&ask.spec.ext, self.cx.at);
        // The core hands on no status of a refused create: so what would refuse it is read first.
        let open = match self.open(&bound)? {
            Ok(open) => open,
            Err(word) => return refused(word),
        };
        let Some(size) = offered_size(&ask, &open.tariff) else {
            return refused(said::OFFER_CHANGED);
        };
        if now >= ask.offer.expires || now >= ask.offer.latest_accept {
            return refused(said::OFFER_EXPIRED);
        }
        if let Err(why) = self.room(&bound, &open.meter, &ext.volume_mounts) {
            return refused(why.word);
        }
        // Something is known of this key there and no row here knows it: it is not taken up.
        match self.read(&bound, wire::sandbox(&ask.create_key))?.status {
            404 => {}
            200..=299 => return refused(words::NOT_ITS_OWN),
            _ => return Err(unreadable("the sandbox")),
        }
        let request = price::timeout_s(ext.run_ms).and_then(|timeout_s| {
            wire::create(&Create {
                key: &ask.create_key,
                tag: &bound.tag,
                image: &ext.image,
                size: &size,
                timeout_s,
                idle_s: guard::IDLE_S,
                volumes: &ext.volume_mounts,
                offline: ext.network_egress == NetworkEgress::None,
                accept_by: ask.offer.latest_accept,
            })
        });
        let request = bound.with_login(request.ok_or_else(|| unreadable("the offer's times"))?);
        let names = ext.volume_mounts.iter();
        let about = About::Create {
            offer_digest: idem::offer_digest(&ask.offer),
            ends_at: ask.offer.ends_at,
            volumes: names.map(|one| wire::volume_name(&one.volume)).collect(),
            growth_bytes: growth(&ext.volume_mounts).ok_or_else(|| unreadable("the volumes"))?,
            ctx: ask.ctx,
            create_key: ask.create_key,
            effect: ask.effect,
        };
        let batch = self.send(ports::CREATE, request, ask.create_key, about)?;
        answer(&RentState::Requested, batch)
    }
}

/// The size of the box, when the offer is the one this pack makes for the workload at today's tariff, whole. What the
/// scheduler wrote into it is not looked at.
fn offered_size(ask: &Up, tariff: &Tariff) -> Option<Size> {
    let asked = ComputeOffer {
        bucket: None,
        pay: None,
        ..ask.offer.clone()
    };
    let (spec, funding) = (&ask.spec, &asked.funding);
    let held = ask.link.is_empty() && never(spec, &asked.unit, funding).is_empty();
    let size = sizes(spec)
        .into_iter()
        .find(|size| class(size) == asked.class)?;
    let ours = offer(&ask.ctx, spec, &size, tariff, funding, asked.quoted_at).ok()?;
    (held && ours == asked).then_some(size)
}
