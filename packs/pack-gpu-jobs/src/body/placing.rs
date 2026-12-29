//! The placing loop: one pass over the open orders. An open order holds no device and no money; attempt n + 1 is
//! not placed while attempt n is open; an attempt whose end is not known is not placed again.

mod boxes;
mod candidate;
mod choice;
mod lanes;
mod line;

use super::cards::{Cards, Holder};
use super::renting::claim;
use super::{Call, answer, numbered, part, parted, refuse};
use super::{orders, place_exit, renting};
use crate::after::{AfterPick, RetryPolicy, after_rule, pick_of, retry_schedule};
use crate::decider::{self, SlotPolicy};
use crate::fleet::cache::Warm;
use crate::fleet::card;
use crate::fleet::disk::{self, Book};
use crate::fleet::window::{self, Terms};
use crate::forms::{
    AttemptPhase, AttemptRef, AttemptRow, Blocker, BoxDownRow, BoxRow, BoxState, CancelRow,
    DECIDED_BY_DEFAULT, Decision, End, OfferRow, OpenRow, OrderRow, OrderStands, OrderState,
    OrderStateRow, PassReport, PlacementRow, RentState, Rental, SlotAnswer, SteerLevel, SteerRow,
    Wait, WorkloadRow, slots,
};
use crate::{blocker, fit, keys, kinds, ports, purposes, rank, words};
use boxes::boxes_looked_up;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Expected, RowKey};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// The key one attempt is known by at a scope and at a provider. A retry is a new attempt under a new key.
pub(crate) fn attempt_key(order: Id, n: u16) -> Id {
    Id::of(purposes::ATTEMPT_KEY, &[order.as_bytes(), &n.to_be_bytes()])
}

// Only a placement with no attempt by the end of its start window can
// take the unasked-launch cancellation path, never a serving lookup.
fn expired_placement(
    placement: &PlacementRow,
    n: u16,
    now: Moment,
    window_ms: u64,
) -> Option<AttemptRow> {
    fit::window_passed(placement.at, now, window_ms).then_some(AttemptRow {
        phase: AttemptPhase::Unconfirmed,
        key: placement.key,
        machine: placement.machine,
        try_number: u32::from(n),
        cutoff_at: None,
        started_at: now,
        end: None,
        unconfirmed_since: Some(now),
        launch_not_asked: true,
        lookup_erred_since: None,
        output_owed_since: None,
        scope_not_known: false,
    })
}

struct Waiting {
    id: Id,
    order: OrderRow,
    state: OrderStateRow,
    next: u16,
    started_before: bool,
    scope: Option<Place>,
    company: Option<Id>,
    steering: Option<SteerRow>,
    /// What its lead bound beside it, and why that keeps it from every machine at this pass.
    terms: Option<Terms>,
    closed: Option<Blocker>,
}

/// True when an ended attempt is a proved zero-use veto taken before any launch was asked
/// of the scope: a measured admission, or the daily hours that closed between the placement
/// and the launch. Such a refusal is not a workload failure and does not consume the finite
/// after-retry count or strand `retry_safe = false`.
/// So is the veto of a leased disk; the same word on a request with the scalar alone is not.
/// And so is a carrier's cooldown that was recorded since the placement.
fn is_measured_presend_veto(
    call: &Call,
    order: &OrderRow,
    attempt: &AttemptRow,
    end: &End,
) -> bool {
    let of_a_leased_disk = || {
        let workload = RowKey::by_id(kinds::WORKLOAD, order.workload);
        [words::DISK_SHORT, words::DISK_UNKNOWN].contains(&end.cause)
            && call
                .row::<WorkloadRow>(&workload)
                .is_some_and(|pinned| !disk::named(&pinned.pin.require).is_empty())
    };
    attempt.phase == AttemptPhase::Ended
        && attempt.launch_not_asked
        && end.occupied_ms == 0
        && end.exit.is_none()
        && end.checkpoint.is_none()
        && (crate::fleet::admission::is_admission_word(&end.cause)
            || end.cause == words::WINDOW_CLOSED
            || crate::fleet::boxes::is_cooldown_word(&end.cause)
            || of_a_leased_disk())
}

fn apply_after_pick(pick: AfterPick, end: &End, state: &mut OrderStateRow) -> Option<OrderState> {
    match pick {
        AfterPick::Done => Some(OrderState::Done),
        AfterPick::GiveUp => Some(OrderState::GivenUp {
            why: end.cause.clone(),
        }),
        AfterPick::RetryNow => None,
        AfterPick::RetryAt(at) => {
            state.retry_not_before = Some(at);
            None
        }
    }
}

/// What follows an attempt's end, once: the after rule's pick, or another step the end allows where a decider is named
/// and picks it. The state the order closes with; `None`: it goes on.
fn after_end(
    call: &Call,
    order: &OrderRow,
    attempt: &AttemptRow,
    end: &End,
    state: &mut OrderStateRow,
    retry: &RetryPolicy,
    now: Moment,
) -> Option<OrderState> {
    if is_measured_presend_veto(call, order, attempt, end) {
        return None;
    }
    let pinned = call.row::<WorkloadRow>(&RowKey::by_id(kinds::WORKLOAD, order.workload))?;
    let tries = &state.tries_by_cause;
    let (default_pick, rule) = after_rule(order, &pinned.pin, end, tries, retry, now);
    // A retry stays lawful once the rule's own tries are used: it then waits as the next one would have.
    let schedule = retry_schedule(&end.cause, order, tries, retry);
    let retry_at = schedule.map(|(_, _, wait)| Moment(now.0.saturating_add(wait)));
    let (tried, retry_safe) = (attempt.try_number, pinned.pin.retry_safe);
    let ended = format!(
        "cause={}, tries={tried}, retry_safe={retry_safe}",
        end.cause
    );
    let told = |option: &String| {
        let step = match pick_of(option, retry_at) {
            Some(AfterPick::RetryAt(at)) => {
                format!("try again in {} ms", at.0.saturating_sub(now.0))
            }
            Some(AfterPick::RetryNow) => "try again at once".to_owned(),
            _ => "close the order".to_owned(),
        };
        (option.clone(), format!("{step}: {ended}"))
    };
    let facts: Vec<_> = rule.options.iter().map(told).collect();
    let chosen = decide(call, slots::AFTER, rule, &facts);
    let pick = pick_of(&chosen.pick, retry_at).unwrap_or(default_pick);
    *state
        .tries_by_cause
        .entry(end.cause.as_str().to_string())
        .or_default() += 1;
    apply_after_pick(pick, end, state)
}

impl Waiting {
    fn level(&self) -> SteerLevel {
        self.steering.as_ref().map(|s| s.level).unwrap_or_default()
    }

    /// Its `Until` time passed before an attempt was made: this pass gives it up, so it takes no share.
    fn expired(&self, now: Moment) -> bool {
        !self.started_before && matches!(self.order.wait, Wait::Until(until) if until <= now)
    }

    /// What a decider is told of the order when it ranks the line, in one phrase. An order that names no request has
    /// its workload's.
    fn facts(&self, now: Moment) -> String {
        let (order, request) = (&self.order, &self.order.request);
        let waits = match order.wait {
            Wait::No => "not at all".to_owned(),
            Wait::Until(until) => format!("{} ms more", until.0.saturating_sub(now.0)),
            Wait::Open => "as long as it takes".to_owned(),
        };
        let devices = request.devices.iter();
        let devices: Vec<String> = devices
            .map(|one| format!("{} {} of {} MiB", one.count, one.kind, one.memory_mib))
            .collect();
        format!(
            "class={:?}, waits {waits}, placed {} ms ago, tries={}, asks for devices [{}], \
             {} MiB memory and {} threads",
            order.class,
            now.0.saturating_sub(order.placed_at.0),
            self.next - 1,
            devices.join(", "),
            request.memory_mib,
            request.threads,
        )
    }

    /// Rank determines the order of checks, not eligibility. Recheck caps here because an
    /// earlier placement in this pass may have filled them.
    fn before_fit(
        &self,
        call: &Call,
        caps: &BTreeMap<String, Value>,
        capped: &BTreeMap<String, u32>,
    ) -> Vec<Blocker> {
        let mut blocked = Vec::from_iter(self.closed.clone());
        if let Some(at) = self.state.retry_not_before.filter(|at| *at > call.cx.at) {
            let retry = Blocker {
                clears_at: Some(at),
                ..blocker::because(words::RETRY_NOT_BEFORE, None)
            };
            // The wait a decider picked stands as it was told, with the Setting that says how long.
            let told = match &self.state.state {
                OrderState::Open { blocked, .. } => blocked.as_slice(),
                _ => &[],
            };
            let same =
                |why: &&Blocker| (&why.word, why.clears_at) == (&retry.word, retry.clears_at);
            blocked.push(told.iter().find(same).unwrap_or(&retry).clone());
        }
        if self
            .order
            .after
            .is_some_and(|before| call.state(before).map(|s| s.state) != Some(OrderState::Done))
        {
            blocked.push(blocker::because(words::AFTER_ORDER, None));
        }
        for cap in &self.order.limits.caps {
            let used = i64::from(capped.get(cap).copied().unwrap_or(0));
            if caps
                .get(cap)
                .and_then(Value::as_int)
                .is_some_and(|max| used >= max)
            {
                blocked.push(blocker::because(words::CAP_FULL, None));
            }
        }
        blocked
    }
}

/// The worlds `gpu.order.steer.worlds` enrolls, each by its id in hex: a list of the ids (as texts or as names), or a
/// map from an id to `true`, or to a text or a name (a label, which groups nothing); `false` enrolls nothing. Empty
/// (the default): no cohort, and RANK alone decides.
fn worlds(call: &Call) -> BTreeSet<String> {
    let hex = |text: &str| {
        let s = text.trim().to_ascii_lowercase();
        (!s.is_empty()).then_some(s)
    };
    let listed = |value: &Value| {
        value
            .as_text()
            .or(value.as_name().map(Name::as_str))
            .and_then(hex)
    };
    let enrolled = |on: &Value| matches!(on, Value::Bool(true) | Value::Text(_) | Value::Name(_));
    match call.setting(&keys::STEER_WORLDS) {
        Some(Value::List(worlds)) => worlds.iter().filter_map(listed).collect(),
        Some(Value::Map(worlds)) => worlds
            .iter()
            .filter(|(_, on)| enrolled(on))
            .filter_map(|(world, _)| hex(world))
            .collect(),
        _ => BTreeSet::new(),
    }
}

/// The share is the stored world's, never a label, a wish or a narrower place. When
/// steering is configured, scope every explanation to its stored place, including
/// ordinary jobs. With the setting empty keep the original RANK decision unchanged.
fn cohort(
    call: &Call,
    worlds: &BTreeSet<String>,
    id: Id,
    order: &OrderRow,
) -> (Option<Place>, Option<Id>) {
    if worlds.is_empty()
        && call
            .view
            .get(&part(crate::fleet::wake::INTAKE, id, &[]))
            .is_none()
    {
        return (None, None);
    }
    let place = call
        .view
        .get(&RowKey::by_id(kinds::ORDER, id))
        .expect("order just read")
        .place;
    let enrolled = order.rent_from.is_none() && worlds.contains(&place.world.to_hex());
    (Some(place), enrolled.then_some(place.world))
}

/// A machine share, split by the physical card taken on a multi-device offer.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct CardKey {
    machine: Id,
    device: Option<String>,
}

fn multi_device(offers: &[(Id, OfferRow)], machine: Id) -> bool {
    offers
        .iter()
        .find(|(m, _)| *m == machine)
        .is_some_and(|(_, offer)| offer.facts.devices.len() > 1)
}

/// Only a positive cutoff and a single machine limit prove a finite share.
#[derive(Clone, Copy)]
struct Bound {
    company: Id,
    machine: Id,
    ms: u64,
}

impl Waiting {
    fn bound(&self) -> Option<Bound> {
        let [machine] = self.order.limits.machines.as_slice() else {
            return None;
        };
        if self.order.limits.devices.len() > 1 {
            return None;
        }
        Some(Bound {
            company: self.company?,
            machine: *machine,
            ms: self.order.cutoff_ms.filter(|ms| *ms > 0)?,
        })
    }

    /// Use the same match as placement, not the text of a device limit. A hold
    /// earlier in the pass can change which card an unpinned request would take.
    fn card(&self, machine: Id, offer: &OfferRow) -> Option<CardKey> {
        let device = if offer.facts.devices.len() > 1 {
            let devices = fit::devices_for(&self.order.request, offer, &self.order.limits.devices)?;
            match devices.as_slice() {
                [one] => Some(one.clone()),
                _ => None,
            }
        } else {
            None
        };
        Some(CardKey { machine, device })
    }
}

/// One term per open order, each at most u64::MAX milliseconds. Even a full usize of
/// them fits a u128. A running order without a bound cannot count as free service.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Weight {
    unbounded: bool,
    ms: u128,
}

impl std::fmt::Display for Weight {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.unbounded {
            write!(f, "an order with no finite bound running")
        } else {
            write!(f, "{} ms", self.ms)
        }
    }
}

#[derive(Default)]
struct Shares {
    // (card, company world) -> running + placed weight so far in this pass.
    totals: BTreeMap<(CardKey, Id), Weight>,
}

impl Shares {
    fn add(&mut self, card: CardKey, company: Id, cutoff: Option<u64>) {
        let total = self.totals.entry((card, company)).or_default();
        match cutoff {
            Some(ms) if ms > 0 => total.ms += u128::from(ms),
            _ => total.unbounded = true,
        }
    }

    fn count(
        &mut self,
        machine: Id,
        devices: &[String],
        company: Option<Id>,
        cutoff: Option<u64>,
        split_devices: bool,
    ) {
        let Some(company) = company else {
            return;
        };
        self.add(
            CardKey {
                machine,
                device: None,
            },
            company,
            cutoff,
        );
        if split_devices {
            for dev in devices {
                self.add(
                    CardKey {
                        machine,
                        device: Some(dev.clone()),
                    },
                    company,
                    cutoff,
                );
            }
        }
    }

    fn candidate(&self, card: &CardKey, company: Id, ms: u64) -> Weight {
        let mut total = self
            .totals
            .get(&(card.clone(), company))
            .copied()
            .unwrap_or_default();
        total.ms += u128::from(ms);
        total
    }
}

/// The name of the weave in a cohort order's rank decision.
const STEER_RULE: &str = "gpu.order.steer company_weight_then_level@1";

/// Explain the actual line of checks at the order's place, not a second sort.
fn choice(
    line: &[Id],
    position: usize,
    max: usize,
    job: &Waiting,
    weight: Option<Weight>,
) -> Decision {
    let mut decision = rank::rank_decision(line, position, max);
    if job.company.is_none() {
        return decision;
    }
    let weave = match weight {
        Some(weight) => format!("its company's reserved weight on this card through it ({weight})"),
        None => "after the orders bounded to one card for a positive cutoff".to_string(),
    };
    let level = job.level();
    decision.why = format!(
        "{}; {STEER_RULE}: in its class, {weave}, then age and id; {level:?} in its company",
        decision.why
    );
    decision
}

/// A held order: set aside by its caller. It enters no choice, asks no decider, holds no capacity and uses none of
/// its company's share; its state says why it waits. A hold masks no cancel (read before this) and no expiry: a held
/// order whose `Until` passed before an attempt was made is given up, as the pass gives up any such order.
fn set_aside(
    call: &Call,
    batch: &mut Batch,
    report: &mut PassReport,
    (id, order, started_before): (Id, &OrderRow, bool),
    mut state: OrderStateRow,
    row: &SteerRow,
) -> Result<(), Refusal> {
    if !started_before && matches!(order.wait, Wait::Until(until) if until <= call.cx.at) {
        state.state = OrderState::GivenUp {
            why: words::WAIT_OVER,
        };
        return close(call, batch, report, id, state);
    }
    state.state = OrderState::Open {
        blocked: super::steer::blockers_for(row),
        earliest: None,
    };
    write_state(call, batch, id, state)?;
    report.waiting += 1;
    Ok(())
}

enum FitOutcome {
    Ready(choice::Chosen),
    Blocked(Vec<Blocker>),
    GiveUp(Name),
    Skip,
}

/// A slot remembers the prior rank even if two contenders exchange places.
#[derive(Clone, Copy)]
struct Slot<'a> {
    prior: usize,
    job: &'a Waiting,
}

/// Capacity and weight are charged at once. Draft the placement only once all
/// checks are known, so even the first decision can list later options in order.
struct Start {
    chosen: choice::Chosen,
    devices: Vec<String>,
    position: usize,
    weight: Option<Weight>,
}

struct PassState<'a> {
    call: &'a Call<'a>,
    batch: Batch,
    report: PassReport,
    offers: Vec<(Id, OfferRow)>,
    warm: Warm,
    caps: BTreeMap<String, Value>,
    running: BTreeMap<Id, u32>,
    capped: BTreeMap<String, u32>,
    options: (usize, usize),
    now: Moment,
    shares: Shares,
    lines: BTreeMap<Option<Place>, Vec<Id>>,
    /// What a decider made of the rank slot, by the order it picked or, where it missed, by the rule's pick.
    ranked: BTreeMap<Id, Decision>,
    starts: Vec<Start>,
    book: Book<'a>,
    /// Who has each card, with what this pass placed so far.
    cards: Cards,
    /// The word of `gpu.rank.rule`, and the used part of the lane of each order that lies in one.
    rule: Name,
    parts: BTreeMap<Id, rank::Part>,
    /// Why no part is known where `rule` says `first_come` in the place of `by_share`: the word the port ended with.
    no_parts: Option<Name>,
    /// The orders of this pass that wait, in the order they were served, and where each stands.
    waits: Vec<line::InLine>,
    stands: BTreeMap<Id, OrderStands>,
}

impl PassState<'_> {
    /// `by`, whose attempt has no end, still has the cards of its placement (`Cards::take_by_run`).
    fn still_has(&mut self, order: &OrderRow, placement: &PlacementRow, by: Holder, known: bool) {
        let mut offers = self.offers.iter();
        let offer = offers.find(|(machine, _)| *machine == placement.machine);
        let offer = offer.map(|(_, offer)| offer);
        self.cards
            .take_by_run(offer, placement, &order.request, by, known);
    }

    fn no_fit(&self, job: &Waiting, per_machine: Vec<Vec<Blocker>>, resident: bool) -> FitOutcome {
        // No machine fits now. An order that no offered machine can ever run, or that does not wait, is given
        // up. With no offer at all the order waits: a machine's offer is made again at its next pass.
        if (!resident && !per_machine.is_empty() && blocker::never_by_waiting(&per_machine))
            || job.order.wait == Wait::No
        {
            let why = per_machine
                .iter()
                .flatten()
                .next()
                .map_or(words::NO_MACHINE, |reason| reason.word.clone());
            return FitOutcome::GiveUp(why);
        }
        let mut blocked: Vec<Blocker> = per_machine.into_iter().flatten().collect();
        // A machine the order is limited to that offers nothing is not read as idle: it is not ready.
        blocked.extend(
            job.order
                .limits
                .machines
                .iter()
                .filter(|machine| self.offers.iter().all(|(offered, _)| offered != *machine))
                .map(|machine| Blocker {
                    word: words::MACHINE_NOT_READY,
                    machine: Some(*machine),
                    key: None,
                    clears_at: None,
                }),
        );
        if blocked.is_empty() {
            blocked.push(Blocker {
                word: words::NO_MACHINE,
                machine: None,
                key: Some(keys::SCOPE_FILLED_BY),
                clears_at: None,
            });
        }
        // The box of another order's claim is told as one this order may not use. It gives no order up: a home that
        // offers itself later still takes one.
        let paid = self.offers.iter().filter(|(_, o)| claim::is_paid_box(o));
        blocked.extend(paid.map(|(m, _)| blocker::because(words::NOT_THIS_MACHINE, Some(*m))));
        FitOutcome::Blocked(blocked)
    }

    fn record_blocked(&mut self, job: &Waiting, mut blocked: Vec<Blocker>) -> Result<(), Refusal> {
        let earliest = blocker::earliest(&blocked);
        // No pass looks for a machine before the wait a decider picked is over, as before a retry's.
        let mut waits = blocked.iter();
        let wait = waits.find(|why| why.word == words::RETRY_NOT_BEFORE);
        let not_before = wait.and_then(|why| why.clears_at);
        if let Some(row) = &job.steering {
            blocked = super::steer::with_blockers(blocked, row);
        }
        let waiting = OrderStateRow {
            state: OrderState::Open { blocked, earliest },
            retry_not_before: not_before.or(job.state.retry_not_before),
            ..job.state.clone()
        };
        write_state(self.call, &mut self.batch, job.id, waiting)?;
        self.report.waiting += 1;
        Ok(())
    }

    fn record_give_up(&mut self, job: &Waiting, why: Name) -> Result<(), Refusal> {
        close(
            self.call,
            &mut self.batch,
            &mut self.report,
            job.id,
            OrderStateRow {
                state: OrderState::GivenUp { why },
                ..job.state.clone()
            },
        )
    }

    fn plan_start(
        &mut self,
        job: &Waiting,
        chosen: choice::Chosen,
        position: usize,
        weight: Option<Weight>,
    ) -> Result<(), Refusal> {
        let (id, n, order) = (chosen.order, job.next, &job.order);
        let machine = chosen.machine;
        let key = attempt_key(id, n);
        let offered = self.offers.iter().any(|(m, _)| *m == machine);
        if !offered || !self.promise_disk(job, machine, key) {
            return Ok(());
        }
        let Some((_, offer)) = self.offers.iter_mut().find(|(m, _)| *m == machine) else {
            return Ok(());
        };
        let split = offer.facts.devices.len() > 1;
        let met = self.cards.met(id, &order.request, offer);
        let met = met.as_ref().unwrap_or(offer);
        let devices =
            fit::devices_for(&order.request, met, &order.limits.devices).unwrap_or_default();
        let until = window::cutoff_at(job.terms.as_ref(), order, self.now);
        fit::hold(
            offer,
            &self.book.borne_by_scalar(key, &order.request),
            &devices,
            key,
            until,
        );
        let by = Holder {
            order: id,
            key,
            scope: job.scope,
            served: (self.now, position, order.placed_at),
            until,
        };
        self.cards.take(machine, &devices, &order.request, &by);
        write_state(
            self.call,
            &mut self.batch,
            id,
            OrderStateRow {
                state: OrderState::Placed { n },
                retry_not_before: None,
                ..job.state.clone()
            },
        )?;
        self.report.placed.push((id, n, machine));
        *self.running.entry(order.workload).or_default() += 1;
        order
            .limits
            .caps
            .iter()
            .for_each(|cap| *self.capped.entry(cap.clone()).or_default() += 1);
        self.shares
            .count(machine, &devices, job.company, order.cutoff_ms, split);
        self.starts.push(Start {
            chosen,
            devices,
            position,
            weight,
        });
        Ok(())
    }

    /// Charges the disk of a start to the ledger, before anything else of it is written. A later order of this pass
    /// finds the bytes gone, and so does every other act once the ledger's row lands with the placement.
    fn promise_disk(&mut self, job: &Waiting, machine: Id, key: Id) -> bool {
        let workload = RowKey::by_id(kinds::WORKLOAD, job.order.workload);
        let Some(pinned) = self.call.row::<WorkloadRow>(&workload) else {
            return false;
        };
        let request = &job.order.request;
        let claim = super::place_exit::asker(self.call, &self.book, job.id, None).claim(
            &pinned.pin,
            request,
            machine,
        );
        let attempt = AttemptRef {
            order: job.id,
            n: job.next,
        };
        self.book
            .promise(claim.as_ref(), request, machine, attempt, key)
    }

    fn write_starts(&mut self, by_id: &BTreeMap<Id, &Waiting>) -> Result<(), Refusal> {
        let mut expected_evidence = BTreeSet::new();
        for start in std::mem::take(&mut self.starts) {
            let id = start.chosen.order;
            let job = by_id[&id];
            let n = job.next;
            let machine = start.chosen.machine;
            let rental = claim::rental(self.call, id, n);
            let mut ranked = choice(
                &self.lines[&job.scope],
                start.position,
                self.options.0,
                job,
                start.weight,
            );
            match self.ranked.remove(&id) {
                Some(picked) if picked.by != DECIDED_BY_DEFAULT => ranked = picked,
                // The rule's pick stands, with the reason of the line as it came to be: the miss is added to it.
                Some(missed) => ranked.why.push_str(&missed.why),
                None => {}
            }
            if !self.parts.is_empty() {
                let share = rank::share_reason(self.parts.get(&id));
                ranked.why = format!("{share}; {}", ranked.why);
            }
            let row = PlacementRow {
                machine,
                devices: start.devices,
                box_id: rental.as_ref().map(|rental| rental.box_id),
                hold: rental.as_ref().map(|rental| rental.lease.hold),
                key: attempt_key(id, n),
                ranked,
                placed: start.chosen.placed,
                at: self.now,
            };
            // The start's own check: the order is still open as this pass read it, and attempt n is its next one.
            let mut batch = std::mem::take(&mut self.batch);
            if expected_evidence.insert(machine) {
                batch = crate::fleet::expect_slot_evidence(self.call, batch, machine);
            }
            // Attempt n has one taker: this home, unless its box is the machine that starts it.
            batch = match rental {
                Some(_) => self.call.expect_as_read(batch, claim::key(id, n)),
                None => claim::home_takes(self.call, batch, id, n, &job.order, machine)?,
            };
            let batch = batch
                .expect(part(kinds::OPEN, id, &[]), Expected::Present)
                .expect(numbered(kinds::PLACEMENT, id, n), Expected::Absent);
            self.batch = batch.put(self.call.draft_beside(
                &RowKey::by_id(kinds::ORDER, id),
                numbered(kinds::PLACEMENT, id, n),
                &row,
            )?);
        }
        Ok(())
    }

    fn process(&mut self, job: &Waiting, weight: Option<Weight>) -> Result<(), Refusal> {
        let line = self.lines.entry(job.scope).or_default();
        let position = line.len();
        line.push(job.id);
        // An order whose attempt has a box waits for that box, not for a home.
        if job.expired(self.now) && claim::rental(self.call, job.id, job.next).is_none() {
            return self.record_give_up(job, words::WAIT_OVER);
        }
        if job.terms.is_some() {
            let batch = std::mem::take(&mut self.batch);
            self.batch = window::record(self.call, batch, job.id, job.closed.as_ref())?;
        }
        match self.evaluate(job, false)? {
            FitOutcome::Ready(chosen) => self.plan_start(job, chosen, position, weight),
            FitOutcome::GiveUp(why) => self.record_give_up(job, why),
            FitOutcome::Blocked(mut blocked) => {
                self.stand_in_line(job, &blocked);
                let (batch, reason) = claim::elect(
                    self.call,
                    std::mem::take(&mut self.batch),
                    (job.id, job.next, &job.order),
                    &self.offers,
                    &blocked,
                )?;
                self.batch = batch;
                blocked.extend(reason);
                self.record_blocked(job, blocked)
            }
            FitOutcome::Skip => Ok(()),
        }
    }

    fn ready(&self, job: &Waiting) -> Result<bool, Refusal> {
        Ok(!job.expired(self.now) && matches!(self.evaluate(job, true)?, FitOutcome::Ready(_)))
    }

    /// Stable finite-before-unbounded only in eligible cohort positions. Neither
    /// an ordinary order nor a blocked one contributes a slot to the weave.
    fn finite_first(&self, slots: &mut [Slot]) -> Result<(), Refusal> {
        if !slots
            .iter()
            .any(|s| s.job.company.is_some() && s.job.bound().is_none())
        {
            return Ok(());
        }
        let mut positions = Vec::new();
        let mut ready = Vec::new();
        for (index, slot) in slots.iter().enumerate() {
            if slot.job.company.is_some() && self.ready(slot.job)? {
                positions.push(index);
                ready.push(*slot);
            }
        }
        ready.sort_by_key(|slot| slot.job.bound().is_none());
        for (index, slot) in positions.into_iter().zip(ready) {
            slots[index] = slot;
        }
        Ok(())
    }

    /// One ready head per company, by level then prior RANK. Recheck against the
    /// current offer and caps: the last placement may have taken a device or a cap.
    fn heads(
        &self,
        slots: &[Slot],
        first: Bound,
        card: &CardKey,
        offer: &OfferRow,
    ) -> Result<BTreeMap<Id, (usize, u64)>, Refusal> {
        let mut heads = BTreeMap::from([(first.company, (0, first.ms))]);
        let priority = |i: usize| (slots[i].job.level(), slots[i].prior);
        for (i, slot) in slots.iter().enumerate().skip(1) {
            let Some(bound) = slot.job.bound() else {
                continue;
            };
            if bound.machine != card.machine
                || heads
                    .get(&bound.company)
                    .is_some_and(|&(j, _)| priority(j) <= priority(i))
            {
                continue;
            }
            let met = self.met(slot.job, offer);
            if slot.job.card(bound.machine, &met).as_ref() == Some(card) && self.ready(slot.job)? {
                heads.insert(bound.company, (i, bound.ms));
            }
        }
        Ok(heads)
    }

    /// Exchange only a *ready* card slot with its winner. If the order here cannot
    /// run, it gets its own blockers, not another chance for a later job to start.
    fn weave(&self, slots: &mut [Slot]) -> Result<Option<Weight>, Refusal> {
        let first = slots[0].job;
        let Some(bound) = first.bound() else {
            return Ok(None);
        };
        let Some((_, offer)) = self.offers.iter().find(|(m, _)| *m == bound.machine) else {
            return Ok(None);
        };
        let Some(card) = first.card(bound.machine, &self.met(first, offer)) else {
            return Ok(None);
        };
        if !self.ready(first)? {
            return Ok(None);
        }
        let heads = self.heads(slots, bound, &card, offer)?;
        let cost = |(company, (index, ms)): (Id, (usize, u64))| {
            let job = slots[index].job;
            let weight = self.shares.candidate(&card, company, ms);
            (weight, job.order.placed_at, job.id, index)
        };
        let (weight, _, _, winner) = heads
            .into_iter()
            .map(cost)
            .min()
            .expect("seeded with first");
        slots.swap(0, winner);
        Ok(Some(weight))
    }

    /// Where a decider is named, the order it picks goes before the others of its share and class, and these keep their
    /// order. True: it picked, so the first of `slots` has the next turn, whatever steering would weave there. One
    /// question for the whole chunk, and none while looking ahead.
    fn rank_chunk(&mut self, chunk: &[Id], slots: &mut [Slot]) -> bool {
        let settings = &self.call.cx.settings;
        if chunk.len() < 2 || SlotPolicy::of_settings(settings).filled_by.is_none() {
            return false;
        }
        let rule = Decision {
            // The reason of the line is told once the line is known (`write_starts`).
            why: String::new(),
            ..rank::rank_decision(chunk, 0, self.options.0.max(2))
        };
        let told = rule.options.iter().zip(slots.iter());
        let facts: Vec<_> = told
            .map(|(id, slot)| (id.clone(), slot.job.facts(self.now)))
            .collect();
        let mut decision = decide(self.call, slots::RANK, rule, &facts);
        let picked = decision.options.iter().position(|id| *id == decision.pick);
        let (Some(index), true) = (picked, decision.by != DECIDED_BY_DEFAULT) else {
            self.ranked.insert(chunk[0], decision);
            return false;
        };
        let winner = slots[index].job;
        // A placement tells of the line at its own place alone (`cohort`): not of an order that waits at another, nor
        // what the decider, who was asked about them all, said of it.
        let asked = decision.options.len();
        let mut scopes = slots.iter().map(|slot| slot.job.scope);
        decision
            .options
            .retain(|_| scopes.next() == Some(winner.scope));
        if decision.options.len() < asked {
            decision.why = decider::PICKED.to_owned();
        }
        self.ranked.insert(winner.id, decision);
        slots[..=index].rotate_right(1);
        true
    }

    fn process_class(
        &mut self,
        chunk: &[Id],
        by_id: &BTreeMap<Id, &Waiting>,
    ) -> Result<(), Refusal> {
        let mut slots: Vec<_> = chunk
            .iter()
            .enumerate()
            .map(|(prior, id)| Slot {
                prior,
                job: by_id[id],
            })
            .collect();
        let mut slots = slots.as_mut_slice();
        if self.rank_chunk(chunk, slots) {
            self.process(slots[0].job, None)?;
            slots = &mut slots[1..];
        }
        self.finite_first(slots)?;
        for i in 0..slots.len() {
            let weight = self.weave(&mut slots[i..])?;
            self.process(slots[i].job, weight)?;
        }
        Ok(())
    }
}

/// `gpu.loop.place`: reads the open orders, the offers and the attempts; writes each order's state and its next
/// placement. One pass ends before the next begins: the job fires again only after this act.
pub(super) fn pass(call: &Call) -> Result<Answer, Refusal> {
    let now = call.cx.at;
    let retry = RetryPolicy::of_setting(call.setting(&keys::RETRY).unwrap_or(&Value::Absent));
    let mut offers = call.offers();
    let book = Book::read(call);
    book.charge_scalars(&mut offers);
    let window_ms = call.window_ms();
    let worlds = worlds(call);
    let mut state = PassState {
        call,
        batch: Batch::new(),
        report: PassReport::default(),
        offers,
        warm: Warm::of(call),
        caps: call
            .setting(&keys::CAPS)
            .and_then(Value::as_map)
            .cloned()
            .unwrap_or_default(),
        running: BTreeMap::new(),
        capped: BTreeMap::new(),
        options: (
            call.setting_int(&keys::RANK_OPTIONS_MAX, i64::MAX) as usize,
            call.setting_int(&keys::PLACE_OPTIONS_MAX, i64::MAX) as usize,
        ),
        now,
        shares: Shares::default(),
        lines: BTreeMap::new(),
        ranked: BTreeMap::new(),
        starts: Vec::new(),
        book,
        cards: Cards::default(),
        rule: rank::rule_of(call.setting(&keys::RANK_RULE)),
        parts: BTreeMap::new(),
        no_parts: None,
        waits: Vec::new(),
        stands: BTreeMap::new(),
    };
    let mut waiting = Vec::new();
    for (key, _) in call.rows::<OpenRow>(&kinds::OPEN, &[]) {
        let Some((id, _)) = parted(&key) else {
            continue;
        };
        let (Some(order), Some(mut order_state)) = (
            call.row::<OrderRow>(&RowKey::by_id(kinds::ORDER, id)),
            call.state(id),
        ) else {
            continue;
        };
        if write_pooled(call, &mut state, id, &order_state)? {
            continue;
        }
        let (scope, company) = cohort(call, &worlds, id, &order);
        let last_placement = call.placements(id).pop();
        let last = last_placement.as_ref().map(|(n, _)| *n);
        let attempts = call.attempts(id);
        let started_before = attempts.iter().any(|(_, a)| {
            !a.end
                .as_ref()
                .is_some_and(|e| is_measured_presend_veto(call, &order, a, e))
        });
        let cancel = call.row::<CancelRow>(&part(kinds::CANCEL, id, &[]));
        let cancelled = cancel.is_some();
        if let Some((n, placement)) = last_placement {
            let by = Holder {
                scope,
                ..Holder::placed(id, &order, &placement)
            };
            let split = multi_device(&state.offers, placement.machine);
            let mut count_active = |order: &OrderRow| {
                state.shares.count(
                    placement.machine,
                    &placement.devices,
                    company,
                    order.cutoff_ms,
                    split,
                );
                *state.running.entry(order.workload).or_default() += 1;
                order
                    .limits
                    .caps
                    .iter()
                    .for_each(|cap| *state.capped.entry(cap.clone()).or_default() += 1);
            };
            match attempts
                .into_iter()
                .find(|(m, _)| *m == n)
                .map(|(_, attempt)| attempt)
            {
                // A cancel is the way out of an attempt no machine's launch stands behind: it ends as stopped and
                // the order closes, so nothing is placed again; a key that runs under it after all is one no open
                // order knows, and its machine's next pass stops it.
                Some(attempt)
                    if attempt.phase == AttemptPhase::Unconfirmed
                        && attempt.launch_not_asked
                        && cancelled =>
                {
                    let end = End {
                        cause: words::STOPPED,
                        occupied_ms: 0,
                        exit: None,
                        checkpoint: None,
                    };
                    let ended = AttemptRow {
                        phase: AttemptPhase::Ended,
                        end: Some(end),
                        ..attempt
                    };
                    let batch = std::mem::take(&mut state.batch);
                    state.batch = call.put_as_read(
                        batch,
                        call.draft_beside(
                            &RowKey::by_id(kinds::ORDER, id),
                            numbered(kinds::ATTEMPT, id, n),
                            &ended,
                        )?,
                    );
                    let batch = std::mem::take(&mut state.batch);
                    state.batch =
                        super::serving::record_stop(call, batch, id, cancel, None, &ended)?;
                    close(
                        call,
                        &mut state.batch,
                        &mut state.report,
                        id,
                        OrderStateRow {
                            state: OrderState::Cancelled,
                            ..order_state
                        },
                    )?;
                    continue;
                }
                // Its box is over and its machine tells nothing more: the attempt is lost, and the next pass says what
                // follows. What was read home of it stays.
                Some(attempt)
                    if attempt.phase == AttemptPhase::Unconfirmed
                        && claim::box_is_over(call, &placement) =>
                {
                    let last = attempt.unconfirmed_since.unwrap_or(now);
                    let end = End {
                        cause: words::LOST,
                        occupied_ms: last.0.saturating_sub(attempt.started_at.0),
                        exit: None,
                        checkpoint: None,
                    };
                    let lost = AttemptRow {
                        phase: AttemptPhase::Ended,
                        end: Some(end),
                        ..attempt
                    };
                    let batch = std::mem::take(&mut state.batch);
                    state.batch = call.put_as_read(
                        batch,
                        call.draft_beside(
                            &RowKey::by_id(kinds::ORDER, id),
                            numbered(kinds::ATTEMPT, id, n),
                            &lost,
                        )?,
                    );
                    state.report.waiting += 1;
                    continue;
                }
                // An unconfirmed end: the order waits for it, and no attempt is placed again. Its scope may tell
                // the end yet; else the Owner's write-off clears it, from the end of the wait.
                Some(attempt) if attempt.phase == AttemptPhase::Unconfirmed => {
                    state.still_has(&order, &placement, by, false);
                    let blocked = vec![blocker::unconfirmed(&attempt, call.write_off_wait_ms())];
                    let earliest = blocker::earliest(&blocked);
                    write_state(
                        call,
                        &mut state.batch,
                        id,
                        OrderStateRow {
                            state: OrderState::Open { blocked, earliest },
                            ..order_state
                        },
                    )?;
                    state.report.waiting += 1;
                    continue;
                }
                Some(attempt) => match attempt.end.clone() {
                    // Attempt n ended: the after rule says what follows, once. A cancelled order has nothing to follow.
                    // (An attempt that was unconfirmed and whose end the scope told after all is attempt n as well.)
                    Some(end)
                        if (order_state.state == (OrderState::Placed { n })
                            || waits_unconfirmed(&order_state.state))
                            && !cancelled =>
                    {
                        if let Some(closed) =
                            after_end(call, &order, &attempt, &end, &mut order_state, &retry, now)
                        {
                            close(
                                call,
                                &mut state.batch,
                                &mut state.report,
                                id,
                                OrderStateRow {
                                    state: closed,
                                    ..order_state
                                },
                            )?;
                            continue;
                        }
                    }
                    Some(_) => {}
                    // Attempt n is open: attempt n + 1 is not placed. An attempt the scope can tell of again is
                    // unconfirmed no more: its order is placed, as before.
                    None => {
                        let until = attempt.cutoff_at;
                        if waits_unconfirmed(&order_state.state) {
                            write_state(
                                call,
                                &mut state.batch,
                                id,
                                OrderStateRow {
                                    state: OrderState::Placed { n },
                                    ..order_state
                                },
                            )?;
                        }
                        // An open attempt on a machine whose offer is old: its machine does not look it up, so the
                        // placing side writes it unconfirmed. The Owner can then write it off; the machine, back,
                        // takes the state its scope tells. The row is expected as this pass read it: an end the
                        // serving pass wrote meanwhile is never written over with no end.
                        if state
                            .offers
                            .iter()
                            .find(|(machine, _)| *machine == attempt.machine)
                            .is_none_or(|(_, offer)| {
                                fit::window_passed(offer.seen_at, now, window_ms)
                            })
                        {
                            let row = AttemptRow {
                                phase: AttemptPhase::Unconfirmed,
                                unconfirmed_since: Some(now),
                                ..attempt
                            };
                            let batch = std::mem::take(&mut state.batch);
                            state.batch = call.put_as_read(
                                batch,
                                call.draft_beside(
                                    &RowKey::by_id(kinds::ORDER, id),
                                    numbered(kinds::ATTEMPT, id, n),
                                    &row,
                                )?,
                            );
                        }
                        count_active(&order);
                        state.still_has(&order, &placement, Holder { until, ..by }, true);
                        continue;
                    }
                },
                // Placed and not yet taken by its machine: the attempt is open. After the start window the placing
                // side writes it UNCONFIRMED, only while no machine wrote one: it has no word of the machine, which
                // may have launched the key and not yet brought its row. "Never started" is the serving machine's
                // word alone; until then the order waits, and a cancel or the Owner's write-off is its way out.
                None => {
                    let suspended = call
                        .view
                        .get(&super::serving::meter_suspension_key(id, n))
                        .is_some();
                    if !suspended
                        && let Some(row) = expired_placement(&placement, n, now, window_ms)
                    {
                        let attempt_key = numbered(kinds::ATTEMPT, id, n);
                        let batch = std::mem::take(&mut state.batch);
                        state.batch = batch.expect(attempt_key.clone(), Expected::Absent).put(
                            call.draft_beside(&RowKey::by_id(kinds::ORDER, id), attempt_key, &row)?,
                        );
                    }
                    count_active(&order);
                    state.still_has(&order, &placement, by, true);
                    continue;
                }
            }
        }
        // A cancel that waited for its attempt's end: the end is in, and the order closes as cancelled.
        if cancelled {
            close(
                call,
                &mut state.batch,
                &mut state.report,
                id,
                OrderStateRow {
                    state: OrderState::Cancelled,
                    ..order_state
                },
            )?;
            continue;
        }
        // The end its lead bound came, or its workload was withdrawn: nothing of it starts any more, held or not.
        let terms = Terms::of(call, id);
        if let Some(why) = terms.as_ref().and_then(|terms| terms.over(call, &order)) {
            close(
                call,
                &mut state.batch,
                &mut state.report,
                id,
                OrderStateRow {
                    state: OrderState::GivenUp { why },
                    ..order_state
                },
            )?;
            continue;
        }
        // Both writes compare revisions: this batch expects the side row as this pass read it,
        // and a steer's batch expects the order's state as it read it. A steer and a pass made
        // from the same read never both land.
        let steer_key = part(kinds::STEER, id, &[]);
        state.batch = call.expect_as_read(std::mem::take(&mut state.batch), steer_key.clone());
        // The same between a placement and a booking: an order goes to a machine or to the pool.
        let booking = card::booking_key(id);
        state.batch = call.expect_as_read(std::mem::take(&mut state.batch), booking);
        let steering = call.row::<SteerRow>(&steer_key);
        if let Some(row) = steering.as_ref().filter(|row| row.held) {
            let next = last.map_or(1, |n| n + 1);
            state.batch = claim::interrupted(call, std::mem::take(&mut state.batch), id, next)?;
            let job = (id, &order, started_before);
            set_aside(
                call,
                &mut state.batch,
                &mut state.report,
                job,
                order_state,
                row,
            )?;
            continue;
        }
        waiting.push(Waiting {
            id,
            order,
            state: order_state,
            next: last.map_or(1, |n| n + 1),
            started_before,
            scope,
            company,
            steering,
            closed: terms.as_ref().and_then(|terms| terms.closed(call)),
            terms,
        });
    }
    let mut ranked = rank::rank(
        &waiting.iter().map(|w| (w.id, &w.order)).collect::<Vec<_>>(),
        &state.running,
    );
    if state.rule == rank::BY_SHARE {
        match lanes::parts(call, &waiting) {
            Ok(parts) => {
                ranked = rank::by_share(ranked, &parts);
                state.parts = parts;
            }
            // No lane has a known part: the orders stand as `first_come` puts them, and each that waits says so.
            Err(why) => (state.rule, state.no_parts) = (rank::FIRST_COME, Some(why)),
        }
    }
    let by_id: BTreeMap<Id, &Waiting> = waiting.iter().map(|w| (w.id, w)).collect();
    let served_as = |id: &Id| (state.parts.get(id).copied(), by_id[id].order.class);
    let chunks: Vec<&[Id]> = ranked
        .chunk_by(|a, b| served_as(a) == served_as(b))
        .collect();
    for chunk in chunks {
        state.process_class(chunk, &by_id)?;
    }
    state.write_starts(&by_id)?;
    state.write_stands()?;
    state.batch = state.book.write(state.batch)?;
    boxes_looked_up(call, &mut state.batch, now)?;
    Ok(Answer {
        batch: state.batch,
        ..answer(&state.report)
    })
}

/// The order waits for an attempt whose end was not confirmed.
pub(super) fn waits_unconfirmed(state: &OrderState) -> bool {
    matches!(state, OrderState::Open { blocked, .. } if blocked.iter().any(|reason| reason.word == words::ATTEMPT_UNCONFIRMED))
}

/// The decision of a slot: the default rule's, unless a decider is named and picks one of the rule's options. `facts`
/// says one phrase of each option. They are read from several rows, so the question names none of them.
pub(super) fn decide(
    call: &Call,
    slot: Name,
    rule: Decision,
    facts: &[(String, String)],
) -> Decision {
    let policy = SlotPolicy::of_settings(&call.cx.settings);
    let Some(filler) = &policy.filled_by else {
        return rule;
    };
    let Some(ask) = decider::ask_for(slot, &rule, facts, &policy) else {
        return rule;
    };
    let reply: Option<SlotAnswer> = call
        .ask_port(ports::DECIDE, ports::DECIDE_CHOOSE, filler, &ask, None)
        .ok();
    decider::decided(&ask, rule, reply.as_ref(), filler)
}

/// Writes an order's state where the order lies, when it changed, expected as this pass read it: a cancel or a
/// write-off that closed the order meanwhile is not written over.
fn write_state(
    call: &Call,
    batch: &mut Batch,
    id: Id,
    state: OrderStateRow,
) -> Result<(), Refusal> {
    if call.state(id).as_ref() != Some(&state) {
        *batch = call.put_as_read(
            std::mem::take(batch),
            call.draft_beside(
                &RowKey::by_id(kinds::ORDER, id),
                part(kinds::ORDER_STATE, id, &[]),
                &state,
            )?,
        );
    }
    Ok(())
}

/// Writes down how the booking of an order stands that is booked on the pool. Such an order is never placed on a
/// machine of the vault. False: it has no booking, and nothing is written.
fn write_pooled(
    call: &Call,
    state: &mut PassState,
    id: Id,
    row: &OrderStateRow,
) -> Result<bool, Refusal> {
    let Some(pooled) = card::state_of(call, id)? else {
        return Ok(false);
    };
    let is_open = matches!(pooled, OrderState::Open { .. });
    let row = OrderStateRow {
        state: pooled,
        ..row.clone()
    };
    let closed = Terms::of(call, id).and_then(|terms| terms.closed(call));
    let batch = std::mem::take(&mut state.batch);
    state.batch = window::record(call, batch, id, closed.as_ref())?;
    if is_open {
        write_state(call, &mut state.batch, id, row)?;
        state.report.waiting += 1;
        return Ok(true);
    }
    let cancel_key = part(kinds::CANCEL, id, &[]);
    if let Some(cancel) = call.row::<CancelRow>(&cancel_key) {
        let ended = card::after_its_end(call, id, cancel)?;
        let ended = call.draft_beside(&RowKey::by_id(kinds::ORDER, id), cancel_key, &ended)?;
        state.batch = call.put_as_read(std::mem::take(&mut state.batch), ended);
    }
    close(call, &mut state.batch, &mut state.report, id, row)?;
    Ok(true)
}

/// Closes an order: its last state, and it is open no more.
fn close(
    call: &Call,
    batch: &mut Batch,
    report: &mut PassReport,
    id: Id,
    state: OrderStateRow,
) -> Result<(), Refusal> {
    if matches!(
        state.state,
        OrderState::Open { .. } | OrderState::Placed { .. }
    ) {
        return Err(refuse(
            words::ORDER_CLOSED,
            "an order is closed only with a closed state",
        ));
    }
    write_state(call, batch, id, state)?;
    *batch = claim::stop(call, std::mem::take(batch), id)?;
    *batch = std::mem::take(batch).delete(part(kinds::OPEN, id, &[]));
    report.closed.push(id);
    Ok(())
}

#[cfg(test)]
mod window_tests;

#[cfg(test)]
mod steer_proptests {
    use super::*;
    use crate::forms::{
        KeepFree, Limits, NETWORK_NONE, OrderClass, Request, ScopeFacts, SteerAction, SteerArgs,
        SteerLevel, Wishes, WorkloadPin, WorkloadRef,
    };
    use crate::{PACK, body, declaration, jobs, keys, scope_bounds, verbs};
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::decls::grant::{Holder, pack_holder};
    use core_pack_api::rows::scope::{Place, ScopeValue};
    use core_pack_api::rows::store::{BlobHash, ByteRange, Change, Draft, Stamp, View};
    use core_pack_api::{
        ActContext, ActInput, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer,
        PortCall,
    };
    use core_store::Store;
    use proptest::prelude::*;

    struct NoPorts;
    impl CoreCalls for NoPorts {
        fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
            unreachable!()
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            unreachable!()
        }
        fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            panic!("placing/steering must not call ports")
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            unreachable!()
        }
        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            unreachable!()
        }
        fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
            unreachable!()
        }
    }

    fn pid(label: &str) -> Id {
        Id::of(Purpose::new("gpu.prop_test"), &[label.as_bytes()])
    }

    fn level_of(v: u8) -> SteerLevel {
        match v % 4 {
            0 => SteerLevel::Critical,
            1 => SteerLevel::High,
            2 => SteerLevel::Middle,
            _ => SteerLevel::Low,
        }
    }

    fn run_cohort(
        a_jobs: &[(u64, u8, bool)],
        b_jobs: &[(u64, u8, bool)],
    ) -> (Vec<Id>, Vec<Id>, Vec<Id>) {
        let (store, mut write) = Store::open_in_memory();
        let card = pid("card");
        let (wa, wb) = (pid("a"), pid("b"));
        let seq = std::cell::Cell::new(0u64);
        let mut apply = |batch: Batch, at: u64| {
            let n = seq.get() + 1;
            seq.set(n);
            let stamp = Stamp {
                who: pid("writer"),
                when: Moment(at),
                basis: pid(&n.to_string()),
                machine: card,
            };
            write.apply(Change::from_batch(batch, &stamp)).unwrap();
        };
        let offer = OfferRow {
            facts: ScopeFacts {
                machine: card,
                scopes: vec![Name::new("test.local")],
                bounds: [
                    scope_bounds::MINIMUM_CONTRACT,
                    crate::forms::REQUIRE_DEFAULT,
                ]
                .concat(),
                tools: vec![],
                warm: vec![],
                devices: vec![],
                threads_total: 256,
                threads_free: 256,
                memory_total_mib: 0,
                memory_free_mib: 0,
                disk_free_mib: 0,
                running: vec![],
                ended: vec![],
                ready: true,
                drained_since: None,
            },
            execution: Name::new("on"),
            network: vec![],
            roles: vec![],
            accepts: Name::new("any"),
            keep_free: KeepFree::default(),
            drain_cleared_at: None,
            rented: None,
            seen_at: Moment(1),
        };
        let draft = Draft::in_form(
            RowKey::by_id(kinds::OFFER, card),
            kinds::OFFER,
            Place::whole_world(pid("home")),
            &offer,
        )
        .unwrap();
        apply(Batch::new().put(draft), 1);

        let worlds_val = Value::List(vec![Value::Text(wa.to_hex()), Value::Text(wb.to_hex())]);
        let call_verb = |store: &Store, world: Id, verb: Name, args: Vec<u8>, at: u64, n: u64| {
            let actor = if verb == jobs::LOOP_PLACE {
                pack_holder(&PACK)
            } else {
                Holder::person(pid("lead"))
            };
            let mut settings: BTreeMap<Name, Value> = declaration()
                .keys
                .into_iter()
                .map(|k| (k.name, k.default))
                .collect();
            settings.insert(keys::STEER_WORLDS, worlds_val.clone());
            let cx = ActContext {
                actor,
                for_whom: actor,
                place: Place::whole_world(world),
                settings,
                at: Moment(at),
                act: pid(&format!("act-{n}")),
                scope: ScopeValue::nothing(actor.id, Moment(at)),
            };
            let frame = ActInput {
                args,
                ..ActInput::default()
            };
            body()
                .call(&verb, &cx, &store.snapshot(), &frame.encode(), &NoPorts)
                .unwrap()
        };

        let pin = WorkloadPin {
            spec: b"prop".to_vec(),
            scope_form: Name::new("test.local"),
            args: vec![],
            request: Request {
                threads: 1,
                ..Request::default()
            },
            network: NETWORK_NONE,
            require: vec![],
            outputs: vec![],
            retry_safe: false,
            resumable: false,
        };
        let mut pin_for = |world: Id| -> Id {
            let ans = call_verb(
                &store,
                world,
                verbs::WORKLOAD_PIN,
                postcard::to_allocvec(&pin).unwrap(),
                1,
                seq.get(),
            );
            apply(ans.batch, 1);
            postcard::from_bytes::<WorkloadRef>(&ans.output)
                .unwrap()
                .workload
        };
        let (pin_a, pin_b) = (pin_for(wa), pin_for(wb));

        let mut place_jobs =
            |world: Id, wl: Id, jobs_spec: &[(u64, u8, bool)], base_t: u64| -> Vec<Id> {
                let mut ids = Vec::new();
                for (i, &(ms, lvl, blocked)) in jobs_spec.iter().enumerate() {
                    let t = base_t + i as u64;
                    let key = format!("k-{i}").into_bytes();
                    let mut wishes = Wishes::default();
                    if blocked {
                        wishes.warm.push(crate::forms::WarmInput {
                            name: "missing".into(),
                            is_cache: false,
                        });
                    }
                    let args = crate::forms::PlaceArgs {
                        workload: wl,
                        request: None,
                        cutoff_ms: Some(ms),
                        limits: Limits {
                            machines: vec![card],
                            ..Limits::default()
                        },
                        wishes,
                        class: OrderClass::Normal,
                        wait: Wait::Open,
                        retry_on: vec![],
                        rent_from: None,
                        after: None,
                        output_to: None,
                    };
                    let ans = call_verb(
                        &store,
                        world,
                        verbs::ORDER_PLACE,
                        postcard::to_allocvec(&(args, key.clone())).unwrap(),
                        t,
                        seq.get(),
                    );
                    apply(ans.batch, t);
                    let out: crate::forms::OrderOutcome =
                        postcard::from_bytes(&ans.output).unwrap();
                    let level = level_of(lvl);
                    if level != SteerLevel::Middle {
                        let s = SteerArgs {
                            key,
                            action: SteerAction::Priority(level),
                        };
                        let ans = call_verb(
                            &store,
                            world,
                            verbs::ORDER_STEER,
                            postcard::to_allocvec(&s).unwrap(),
                            t,
                            seq.get(),
                        );
                        apply(ans.batch, t);
                    }
                    ids.push(out.order);
                }
                ids
            };

        let a_ids = place_jobs(wa, pin_a, a_jobs, 10);
        let b_ids = place_jobs(wb, pin_b, b_jobs, 50);
        let pass = call_verb(
            &store,
            pid("home"),
            jobs::LOOP_PLACE,
            postcard::to_allocvec(&()).unwrap(),
            100,
            seq.get(),
        );
        let report: PassReport = postcard::from_bytes(&pass.output).unwrap();
        let placed: Vec<Id> = report.placed.into_iter().map(|(id, _, _)| id).collect();
        (a_ids, b_ids, placed)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        /// Blocked jobs of Company A never change the placed order of eligible jobs, and
        /// reprioritizing Company A never lets a strictly heavier A job overtake a strictly
        /// lighter eligible B job.
        #[test]
        fn cohort_share_and_blocked_zero_weight_laws(
            a_ready in prop::collection::vec((1u64..100, 0u8..4), 1..5),
            a_blocked in prop::collection::vec((1u64..500, 0u8..4), 0..3),
            b_ready in prop::collection::vec((1u64..100, 0u8..4), 1..5),
        ) {
            let a_only: Vec<(u64, u8, bool)> =
                a_ready.iter().map(|&(m, l)| (m, l, false)).collect();
            let b_only: Vec<(u64, u8, bool)> =
                b_ready.iter().map(|&(m, l)| (m, l, false)).collect();
            let (_, _, placed_clean) = run_cohort(&a_only, &b_only);

            // Adding arbitrary blocked jobs (even Critical and huge) to A never changes the order of eligible jobs.
            let mut a_with_blocked = a_only.clone();
            a_with_blocked.extend(a_blocked.iter().map(|&(m, l)| (m, l, true)));
            let (a_ids, b_ids, placed_with_blocked) = run_cohort(&a_with_blocked, &b_only);
            prop_assert_eq!(placed_with_blocked.len(), a_ready.len() + b_ready.len());

            // Within A, eligible jobs appear strictly in stable (level, prior order).
            let mut expected_a: Vec<(SteerLevel, usize, Id, u64)> = a_ready
                .iter()
                .enumerate()
                .map(|(i, &(ms, l))| (level_of(l), i, a_ids[i], ms))
                .collect();
            expected_a.sort_by_key(|&(l, i, _, _)| (l, i));
            let actual_a: Vec<Id> = placed_with_blocked
                .iter()
                .copied()
                .filter(|id| a_ids.contains(id))
                .collect();
            prop_assert_eq!(actual_a, expected_a.iter().map(|x| x.2).collect::<Vec<_>>());

            // Cumulative placed weights are non-decreasing across the woven line.
            let mut expected_b: Vec<(SteerLevel, usize, Id, u64)> = b_ready
                .iter()
                .enumerate()
                .map(|(i, &(ms, l))| (level_of(l), i, b_ids[i], ms))
                .collect();
            expected_b.sort_by_key(|&(l, i, _, _)| (l, i));
            let mut weight_by_id: BTreeMap<Id, u128> = BTreeMap::new();
            let mut sum_a = 0u128;
            for &(_, _, id, ms) in &expected_a {
                sum_a += u128::from(ms);
                weight_by_id.insert(id, sum_a);
            }
            let mut sum_b = 0u128;
            for &(_, _, id, ms) in &expected_b {
                sum_b += u128::from(ms);
                weight_by_id.insert(id, sum_b);
            }
            let weights: Vec<u128> =
                placed_with_blocked.iter().map(|id| weight_by_id[id]).collect();
            prop_assert!(
                weights.windows(2).all(|w| w[0] <= w[1]),
                "non-decreasing cumulative weights: {weights:?}"
            );
            // Adding blocked jobs to A kept the exact same placed sequence as without blocked jobs.
            prop_assert_eq!(placed_clean, placed_with_blocked);
        }
    }
}
