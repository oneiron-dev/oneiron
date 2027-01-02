//! `compute.rent.up`: one box for one key. The create leaves after the act, once, and never again.

use super::quote::{class, never, offer, sizes};
use super::*;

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
            return say(&match row.told {
                None | Some(UpOutcome::Sent) => RentState::Requested,
                Some(UpOutcome::NotConfirmed) => cannot_tell(said::NOT_CONFIRMED),
                Some(_) => RentState::NeverCreated,
            });
        }
        let (ext, now) = (&ask.spec.ext, self.cx.at);
        // The core hands on no status of a refused create: so what would refuse it is read first.
        let (tariff, meter) = match self.open(&bound)? {
            Ok(open) => open,
            Err(word) => return say(&refused(word)),
        };
        let size = offered_size(&ask, &tariff).filter(|_| ask.offer.quoted_at <= now);
        let Some(size) = size else {
            return say(&refused(said::OFFER_CHANGED));
        };
        if now >= ask.offer.expires || now >= ask.offer.latest_accept {
            return say(&refused(said::OFFER_EXPIRED));
        }
        let pending = match self.room(&bound, &meter, &ext.volume_mounts)? {
            Ok(pending) => pending,
            Err(why) => return say(&refused(why.word)),
        };
        // Something is known of this key there and no row here knows it: it is not taken up.
        match self.read(&bound, wire::sandbox(&ask.create_key))?.status {
            404 => {}
            200..=299 => return say(&refused(words::NOT_ITS_OWN)),
            _ => return Err(unreadable("the sandbox")),
        }
        let cap = guard::cap(bound.terms.volume_cap_bytes);
        let request = wire::create(&ask, &bound.tag, &size, cap, &pending);
        let request = request.ok_or_else(|| unreadable("the offer's times"))?;
        let reserved: Option<Reserved> = ext.volume_mounts.iter().map(wire::growth).collect();
        let about = About::Create(CreateRow {
            offer_digest: idem::offer_digest(&ask.offer),
            accept_by: ask.offer.latest_accept,
            ends_at: ask.offer.ends_at,
            reserved: reserved.ok_or_else(|| unreadable("the volumes"))?,
            ctx: ask.ctx,
            create_key: ask.create_key,
            effect: ask.effect,
        });
        let batch = self.send(&bound, ports::CREATE, request, ask.create_key, about)?;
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
    let mut sizes = sizes(spec).into_iter();
    let size = sizes.find(|size| class(size) == asked.class)?;
    let ours = offer(&ask.ctx, spec, &size, tariff, funding, asked.quoted_at).ok()?;
    (held && ours == asked).then_some(size)
}
