//! `compute.rent.up`: one box for one key. The create leaves after the act, once, and never again.

use super::look_up::LEAVES_WITHIN_MS;
use super::quote::{never, no_room, offer, size_of, snapshot};
use super::{Entry, answer, unreadable};
use crate::forms::About;
use crate::price::Size;
use crate::wire::{self, Create};
use crate::{guard, ports, words};
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::Batch;
use forms_compute::NetworkEgress;
use forms_compute::kit::{idem, label, moment};
use forms_compute::names::words as said;
use forms_compute::rent::{ComputeOffer, RentState, Up, UpOutcome};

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
            size: checked.size,
            accept_by: offer.latest_accept,
            gone_by: moment::after(offer.ends_at, guard::DELETED_WITHIN_MS)
                .ok_or_else(|| unreadable("the offer's times"))?,
            ctx: ask.ctx,
            create_key: ask.create_key,
            effect: ask.effect,
        };
        let request = bound.with_login(request);
        let batch = self.send(ports::CREATE, request, ask.create_key, about, None)?;
        answer(&RentState::Requested, batch)
    }

    /// What this exact offer makes, or why it makes nothing: its box would not end by itself, it is not the one this
    /// pack makes for the workload at its own moment, today, whole, or its time is over. What the scheduler wrote into
    /// it is not looked at.
    fn checked(&self, ask: &Up) -> Result<Checked, Name> {
        let (spec, now) = (&ask.spec, self.cx.at);
        let asked = ComputeOffer {
            bucket: None,
            pay: None,
            ..ask.offer.clone()
        };
        let stop_minutes = guard::stop_minutes(&asked.termination).ok_or(words::NO_IDLE_STOP)?;
        let snapshot = snapshot(&asked.image).ok_or(said::OFFER_CHANGED)?;
        let at = (&*asked.region, &*asked.class);
        let ours = offer(&ask.ctx, spec, at, &asked.funding, asked.quoted_at);
        let held = ask.link.is_empty() && never(spec, &asked.unit, &asked.funding).is_empty();
        if !held || asked.quoted_at > now || ours.as_ref() != Ok(&asked) {
            return Err(said::OFFER_CHANGED);
        }
        // Daytona takes no last moment with a create, so one that may leave too late is not asked for.
        let leaves = moment::after(now, LEAVES_WITHIN_MS).ok_or(said::OFFER_EXPIRED)?;
        if leaves >= asked.expires || leaves >= asked.latest_accept {
            return Err(said::OFFER_EXPIRED);
        }
        Ok(Checked {
            size: size_of(spec),
            stop_minutes,
            snapshot,
        })
    }
}
