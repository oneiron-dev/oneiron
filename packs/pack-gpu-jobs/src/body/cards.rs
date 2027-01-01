//! Who has each card, by the pack's own rows.
//!
//! A machine's offer names one run for a card and does not say how that run has it, so an offer read alone shows a
//! taken card as taken alone. The placements know more: an order takes a card alone or shares it, and states the
//! memory it takes there. A card that only sharers have, each with its memory stated, is shown to an order that shares
//! and fits beside them as a free card with the memory that is left. To every other order it is taken, and so it is
//! when a run this pack does not know is on it.

use super::{Call, numbered};
use crate::device::is_met_by;
use crate::fleet::disk::Book;
use crate::forms::{
    AttemptPhase, AttemptRow, DeviceClaim, DeviceFacts, OfferRow, OrderRow, PlacementRow, Request,
    Sharing,
};
use crate::{fit, kinds};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use std::collections::BTreeMap;

/// One card of one machine, by its id there.
pub(super) type Card = (Id, String);

/// An order whose attempt has a card.
#[derive(Clone, Debug)]
pub(super) struct Holder {
    pub order: Id,
    /// The key of its attempt, by which its machine lists the run.
    pub key: Id,
    /// The place its explanations stay in (`placing::cohort`).
    pub scope: Option<Place>,
    /// The moment of the pass that placed it, its place in that pass's line, and when it was ordered: of two orders the
    /// one with the greater was served after the other.
    pub served: (Moment, usize, Moment),
    pub until: Option<Moment>,
}

impl Holder {
    /// The order `id` under its placement.
    pub fn placed(id: Id, order: &OrderRow, placement: &PlacementRow) -> Holder {
        let mut line = placement.ranked.options.iter();
        let position = match placement.devices.is_empty() {
            true => None,
            false => line.position(|one| *one == placement.ranked.pick),
        };
        Holder {
            order: id,
            key: placement.key,
            scope: None,
            served: (
                placement.at,
                position.unwrap_or(usize::MAX),
                order.placed_at,
            ),
            until: None,
        }
    }
}

/// One order on one card.
struct Taken {
    by: Holder,
    alone: bool,
    /// What it states it takes; 0: it does not say.
    memory_mib: u64,
}

#[derive(Default)]
pub(super) struct Cards {
    taken: BTreeMap<Card, Vec<Taken>>,
    /// The cards that sharers have and that an order which takes them alone gets next: no other starts there before it.
    kept: BTreeMap<Card, Id>,
}

/// The order takes what it claims alone.
pub(super) fn alone(request: &Request) -> bool {
    let alone = |claim: &DeviceClaim| claim.count > 0 && claim.sharing == Sharing::Exclusive;
    request.whole_machine || request.devices.iter().any(alone)
}

impl Cards {
    /// What the runs of `offer`'s machine have, by the placements of the open orders. A placement not launched yet has
    /// nothing there.
    pub fn of_machine(call: &Call, offer: &OfferRow) -> Cards {
        let mut cards = Cards::default();
        for (id, n, placement) in call.latest_placements_on(offer.facts.machine) {
            let attempt: Option<AttemptRow> = call.row(&numbered(kinds::ATTEMPT, id, n));
            let order: Option<OrderRow> = call.row(&RowKey::by_id(kinds::ORDER, id));
            let open = attempt.filter(|attempt| attempt.end.is_none());
            if let (Some(attempt), Some(order)) = (open, order) {
                let by = Holder {
                    until: attempt.cutoff_at,
                    ..Holder::placed(id, &order, &placement)
                };
                let known = attempt.phase != AttemptPhase::Unconfirmed;
                cards.take_by_run(Some(offer), &placement, &order.request, by, known);
            }
        }
        cards
    }

    // Both loops must reserve capacity and card shares together. A lease
    // on another volume consumes none of the offer's scratch space.
    pub(super) fn reserve(
        &mut self,
        book: &Book,
        offer: &mut OfferRow,
        machine: Id,
        devices: &[String],
        request: &Request,
        by: &Holder,
    ) {
        let scalar = book.borne_by_scalar(by.key, request);
        fit::hold(offer, &scalar, devices, by.key, by.until);
        self.take(machine, devices, request, by);
    }

    /// `by` has `devices` of `machine`, the first of them for the first unit `request` claims, and so on.
    pub fn take(&mut self, machine: Id, devices: &[String], request: &Request, by: &Holder) {
        let claims = request.devices.iter();
        let units = claims.flat_map(|claim| std::iter::repeat_n(claim, claim.count as usize));
        for (device, claim) in devices.iter().zip(units) {
            let taken = Taken {
                by: by.clone(),
                alone: request.whole_machine || claim.sharing == Sharing::Exclusive,
                memory_mib: claim.memory_mib,
            };
            let card = (machine, device.clone());
            self.taken.entry(card).or_default().push(taken);
        }
    }

    /// The cards an attempt without an end was placed on are taken, unless its machine tells that the run ended. An
    /// attempt whose end is not `known` has them only while its machine lists it.
    pub fn take_by_run(
        &mut self,
        offer: Option<&OfferRow>,
        placement: &PlacementRow,
        request: &Request,
        by: Holder,
        known: bool,
    ) {
        let facts = offer.map(|offer| &offer.facts);
        let ended = facts.is_some_and(|facts| facts.ended.contains(&by.key));
        let listed = facts.is_some_and(|facts| facts.running.iter().any(|run| run.key == by.key));
        if !ended && (known || listed) {
            self.take(placement.machine, &placement.devices, request, &by);
        }
    }

    /// `offer` as the order `id` meets it with `request`; `None`: as it stands.
    pub fn met(&self, id: Id, request: &Request, offer: &OfferRow) -> Option<OfferRow> {
        self.shown(offer, |card, device| {
            self.to_a_request(id, request, card, device)
        })
    }

    /// `offer` with every card that only sharers have shown empty, as it is once they ended, for the order `id`; `None`:
    /// there is no such card.
    pub fn emptied(&self, id: Id, offer: &OfferRow) -> Option<OfferRow> {
        self.shown(offer, |card, device| {
            let shared = self.on(card, device)?.iter().all(|one| !one.alone);
            (shared && !self.kept_from(card, id)).then(|| free(device, device.memory_mib))
        })
    }

    fn shown(
        &self,
        offer: &OfferRow,
        show: impl Fn(&Card, &DeviceFacts) -> Option<DeviceFacts>,
    ) -> Option<OfferRow> {
        let mut shown: Option<OfferRow> = None;
        if self.taken.is_empty() {
            return shown;
        }
        for (at, device) in offer.facts.devices.iter().enumerate() {
            if let Some(device) = show(&(offer.facts.machine, device.id.clone()), device) {
                let shown = shown.get_or_insert_with(|| offer.clone());
                shown.facts.devices[at] = device;
            }
        }
        shown
    }

    /// The orders on a card, when the pack knows every run there; `None`: nobody, or a run it does not know.
    fn on(&self, card: &Card, device: &DeviceFacts) -> Option<&Vec<Taken>> {
        let known = |taken: &&Vec<Taken>| match device.held_by {
            Some(key) => taken.iter().any(|one| one.by.key == key),
            None => true,
        };
        self.taken.get(card).filter(known)
    }

    fn to_a_request(
        &self,
        id: Id,
        request: &Request,
        card: &Card,
        device: &DeviceFacts,
    ) -> Option<DeviceFacts> {
        let taken = self.on(card, device)?;
        let could = |claim: &&DeviceClaim| claim.count > 0 && is_met_by(claim, device);
        let claims: Vec<&DeviceClaim> = request.devices.iter().filter(could).collect();
        let shares =
            |claim: &DeviceClaim| !request.whole_machine && claim.sharing == Sharing::Shared;
        // Where each of them takes the card alone the offer says it all, as it always did.
        let nobody_shares =
            taken.iter().all(|one| one.alone) && !claims.iter().any(|one| shares(one));
        if claims.is_empty() || nobody_shares {
            return None;
        }
        let left = left(device, taken).filter(|_| !self.kept_from(card, id));
        let fits = |claim: &DeviceClaim| claim.memory_mib > 0 && left >= Some(claim.memory_mib);
        if let Some(left) = left.filter(|_| claims.iter().all(|one| shares(one) && fits(one))) {
            return Some(free(device, left));
        }
        let ends = taken.iter().map(|one| one.by.until);
        let busy_until = match claims.iter().all(|one| shares(one)) {
            true => ends.flatten().min(),
            false => ends
                .collect::<Option<Vec<_>>>()
                .and_then(|all| all.into_iter().max()),
        };
        Some(DeviceFacts {
            held_by: device.held_by.or(taken.first().map(|one| one.by.key)),
            busy_until,
            ..device.clone()
        })
    }

    /// The order `id` gets the card next: no other starts there before it.
    pub fn keep(&mut self, card: Card, id: Id) {
        self.kept.entry(card).or_insert(id);
    }

    pub fn kept_for(&self, card: &Card) -> Option<Id> {
        self.kept.get(card).copied()
    }

    fn kept_from(&self, card: &Card, id: Id) -> bool {
        self.kept_for(card).is_some_and(|other| other != id)
    }

    /// The order served last of those on one of `cards`, and whether it has its card alone.
    pub fn last_served<'a>(
        &'a self,
        cards: impl IntoIterator<Item = &'a Card>,
    ) -> Option<(&'a Holder, bool)> {
        let taken = cards.into_iter().filter_map(|card| self.taken.get(card));
        let last = taken
            .flatten()
            .max_by_key(|one| (one.by.served, one.by.order))?;
        Some((&last.by, last.alone))
    }
}

fn free(device: &DeviceFacts, memory_mib: u64) -> DeviceFacts {
    DeviceFacts {
        memory_mib,
        held_by: None,
        busy_until: None,
        ..device.clone()
    }
}

/// The memory nobody on the card stated; `None`: somebody has it alone, or does not say what it takes.
fn left(device: &DeviceFacts, taken: &[Taken]) -> Option<u64> {
    taken.iter().try_fold(device.memory_mib, |left, one| {
        let stated = !one.alone && one.memory_mib > 0;
        left.checked_sub(one.memory_mib).filter(|_| stated)
    })
}
