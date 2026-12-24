//! The line of the orders that wait: where each stands, and what is kept for it (`forms::OrderStands`).

use super::*;
use crate::body::cards::{self, Card};
use crate::device::is_met_by;
use crate::forms::{DeviceClaim, DeviceFacts, OrderStands};

/// An order that waits, as the ones after it in the line see it.
pub(super) struct InLine {
    id: Id,
    scope: Option<Place>,
    /// The cards it waits for.
    cards: BTreeSet<Card>,
}

impl PassState<'_> {
    /// The offer as this order meets it: with the warm trees it may use, and with the cards it may share.
    pub(super) fn met<'o>(&self, job: &Waiting, offer: &'o OfferRow) -> Cow<'o, OfferRow> {
        let warm = self.warm.meets(self.call, job.id, &job.order, offer);
        let shared = self.cards.met(job.id, &job.order.request, &warm);
        shared.map_or(warm, Cow::Owned)
    }

    /// The order waits, for the reasons in `blocked`: it takes its stand in the line.
    pub(super) fn stand_in_line(&mut self, job: &Waiting, blocked: &[Blocker]) {
        let cards = self.waited_for(job, blocked);
        if let Some(stands) = self.stands(job, &cards) {
            self.stands.insert(job.id, stands);
        }
        if cards::alone(&job.order.request) {
            self.keep_a_card(job, &cards, blocked);
        }
        self.waits.push(InLine {
            id: job.id,
            scope: job.scope,
            cards,
        });
    }

    /// The cards the order could take, on each machine where taken cards keep it out.
    fn waited_for(&self, job: &Waiting, blocked: &[Blocker]) -> BTreeSet<Card> {
        let (claims, allowed) = (&job.order.request.devices, &job.order.limits.devices);
        let could = |device: &DeviceFacts| {
            let claimed = |claim: &DeviceClaim| claim.count > 0 && is_met_by(claim, device);
            (allowed.is_empty() || allowed.contains(&device.id)) && claims.iter().any(claimed)
        };
        let mut cards = BTreeSet::new();
        for (machine, offer) in &self.offers {
            let mut reasons = blocked.iter().filter(|one| one.machine == Some(*machine));
            if reasons.any(|one| one.word == words::DEVICE_BUSY) {
                let devices = offer.facts.devices.iter().filter(|device| could(device));
                cards.extend(devices.map(|device| (*machine, device.id.clone())));
            }
        }
        cards
    }

    /// An order stands behind the nearest one before it in the line that waits for one of the same cards (for any, when
    /// it waits for no card), by the rule of the line. With none before it, it stands behind the order served last on
    /// one of the cards. `None`: it waits for no order and no card, and its state says it all. Its explanation stays at
    /// its own place, as its decisions do (`cohort`).
    fn stands(&self, job: &Waiting, cards: &BTreeSet<Card>) -> Option<OrderStands> {
        let kept_for = |id: Id| {
            cards
                .iter()
                .any(|card| self.cards.kept_for(card) == Some(id))
        };
        let shares = !cards::alone(&job.order.request);
        let before = self.waits.iter().rev().find(|one| {
            one.scope == job.scope && (cards.is_empty() || !one.cards.is_disjoint(cards))
        });
        if let Some(before) = before {
            let (rule, why) = if shares && kept_for(before.id) {
                (rank::ALONE, None)
            } else {
                (self.rule.clone(), self.no_parts.clone())
            };
            return Some(OrderStands {
                waits_behind: Some(before.id),
                rule,
                why,
            });
        }
        if cards.is_empty() {
            return None;
        }
        let last = self.cards.last_served(cards);
        let kept = cards.iter().any(|card| self.cards.kept_for(card).is_some());
        let memory_frees = shares && !kept && last.is_some_and(|(_, alone)| !alone);
        let in_sight = last.filter(|(holder, _)| holder.scope == job.scope);
        Some(OrderStands {
            waits_behind: in_sight.map(|(holder, _)| holder.order),
            rule: if memory_frees { rank::FIT } else { rank::ALONE },
            why: None,
        })
    }

    /// Only orders that share keep this one from a card it takes alone: it gets that card next. A later order that
    /// shares and fits would else start beside them, and one after that, and the card would never be empty.
    fn keep_a_card(&mut self, job: &Waiting, cards: &BTreeSet<Card>, blocked: &[Blocker]) {
        let only_busy = |machine: Id| {
            let mut reasons = blocked.iter().filter(|one| one.machine == Some(machine));
            cards.iter().any(|(on, _)| *on == machine)
                && reasons.all(|one| one.word == words::DEVICE_BUSY)
        };
        let next = self.offers.iter().find_map(|(machine, offer)| {
            let emptied = self
                .cards
                .emptied(job.id, offer)
                .filter(|_| only_busy(*machine))?;
            let allowed = &job.order.limits.devices;
            let devices = fit::devices_for(&job.order.request, &emptied, allowed)?;
            Some((*machine, devices))
        });
        if let Some((machine, devices)) = next {
            for device in devices {
                self.cards.keep((machine, device), job.id);
            }
        }
    }

    /// Writes beside each order that waits where it stands, when that changed, and takes the row of an order that waits
    /// no more.
    pub(super) fn write_stands(&mut self) -> Result<(), Refusal> {
        let call = self.call;
        let rows = call.rows::<OrderStands>(&kinds::STANDS, &[]).into_iter();
        let written: BTreeMap<Id, OrderStands> = rows
            .filter_map(|(key, stands)| Some((parted(&key)?.0, stands)))
            .collect();
        let mut batch = std::mem::take(&mut self.batch);
        for id in written.keys().filter(|id| !self.stands.contains_key(*id)) {
            batch = batch.delete(part(kinds::STANDS, *id, &[]));
        }
        for (id, stands) in &self.stands {
            if written.get(id) != Some(stands) {
                let beside = RowKey::by_id(kinds::ORDER, *id);
                let row = call.draft_beside(&beside, part(kinds::STANDS, *id, &[]), stands)?;
                batch = call.put_as_read(batch, row);
            }
        }
        self.batch = batch;
        Ok(())
    }
}
