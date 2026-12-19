//! The placing loop: one pass over the open orders. An open order holds no device and no money; attempt n + 1 is
//! not placed while attempt n is open; an attempt whose end is not known is not placed again.

use super::{Call, answer, numbered, part, parted, refuse};
use crate::after::{AfterPick, RetryPolicy, after_rule};
use crate::decider::{SlotPolicy, ask_for, decided};
use crate::forms::{
    AttemptPhase, AttemptRow, Blocker, BoxDownRow, BoxRow, BoxState, CancelRow, Decision, End,
    OfferRow, OpenRow, OrderRow, OrderState, OrderStateRow, PassReport, PlacementRow, RentState,
    SlotAnswer, SteerLevel, SteerRow, Wait, WorkloadRow, slots,
};
use crate::{blocker, fit, keys, kinds, place, ports, purposes, rank, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Expected, RowKey};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The key one attempt is known by at a scope and at a provider. A retry is a new attempt under a new key.
pub(super) fn attempt_key(order: Id, n: u16) -> Id {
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
    })
}

struct Waiting {
    id: Id,
    order: OrderRow,
    state: OrderStateRow,
    next: u16,
    company: Option<Id>,
    steering: Option<SteerRow>,
}

impl Waiting {
    fn level(&self) -> SteerLevel {
        self.steering.as_ref().map(|s| s.level).unwrap_or_default()
    }

    /// Its `Until` time passed before an attempt was made: this pass gives it up, so it takes no share.
    fn expired(&self, now: Moment) -> bool {
        self.next == 1 && matches!(self.order.wait, Wait::Until(until) if until <= now)
    }

    /// Rank determines the order of checks, not eligibility. Recheck caps here because an
    /// earlier placement in this pass may have filled them.
    fn before_fit(
        &self,
        call: &Call,
        caps: &BTreeMap<String, Value>,
        capped: &BTreeMap<String, u32>,
    ) -> Vec<Blocker> {
        let mut blocked = Vec::new();
        if let Some(at) = self.state.retry_not_before.filter(|at| *at > call.cx.at) {
            blocked.push(Blocker {
                clears_at: Some(at),
                ..blocker::because(words::RETRY_NOT_BEFORE, None)
            });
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

/// The company of an order of an enrolled cohort: the world of the place its row is stored at, which the Gate
/// wrote and no caller names. No label, workload, wish or narrower place buys another share. An order that may
/// rent a box is no home job and is in no cohort.
fn company(call: &Call, worlds: &BTreeSet<String>, id: Id, order: &OrderRow) -> Option<Id> {
    if worlds.is_empty() || order.rent_from.is_some() {
        return None;
    }
    let world = call.view.get(&RowKey::by_id(kinds::ORDER, id))?.place.world;
    worlds.contains(&world.to_hex()).then_some(world)
}

/// One card bucket in a cohort: a single machine, and on a multi-device machine an optional pinned device id.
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

/// Only a single machine limit (and at most one device limit) with a positive cutoff binds an order to a card.
/// A wish, a role or an offered machine is not a bound. Unbounded orders keep their prior order behind finite peers.
fn card_bounds(order: &OrderRow, offers: &[(Id, OfferRow)]) -> Option<(CardKey, u64)> {
    let [machine] = order.limits.machines.as_slice() else {
        return None;
    };
    let ms = order.cutoff_ms.filter(|ms| *ms > 0)?;
    let device = match order.limits.devices.as_slice() {
        [] => None,
        [dev] => multi_device(offers, *machine).then(|| dev.clone()),
        _ => return None,
    };
    Some((
        CardKey {
            machine: *machine,
            device,
        },
        ms,
    ))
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

/// The rank decision a placement keeps. Outside an enrolled cohort it is the default rule's over the line, as it
/// was. An order of a cohort is told of its own company's orders only, never another company's: the default rule's
/// decision over its company's part of the line, with the weave in its reason (its company's reserved weight on its
/// card through it, then its level within its company).
fn choice(
    line: &[Id],
    position: usize,
    max: usize,
    job: &Waiting,
    weight: Option<Weight>,
    own_lines: &BTreeMap<Id, Vec<Id>>,
) -> Decision {
    let Some(company) = job.company else {
        return rank::rank_decision(line, position, max);
    };
    let own = own_lines.get(&company).map(Vec::as_slice).unwrap_or(&[]);
    let at = own.iter().position(|id| *id == job.id).unwrap_or_default();
    let mut decision = rank::rank_decision(own, at, max);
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

/// Each enrolled company's own waiting orders in class, bounded-then-unbounded, level-then-prior order.
/// Used only to keep a cohort placement's rank decision scoped to its own company.
fn build_own_lines(
    ranked: &[Id],
    by_id: &BTreeMap<Id, &Waiting>,
    offers: &[(Id, OfferRow)],
    now: Moment,
) -> BTreeMap<Id, Vec<Id>> {
    let mut own: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    for chunk in ranked.chunk_by(|a, b| by_id[a].order.class == by_id[b].order.class) {
        let mut bounded: BTreeMap<Id, Vec<&Waiting>> = BTreeMap::new();
        let mut later: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
        for id in chunk {
            let job = by_id[id];
            let Some(company) = job.company else {
                continue;
            };
            if !job.expired(now) && card_bounds(&job.order, offers).is_some() {
                bounded.entry(company).or_default().push(job);
            } else {
                later.entry(company).or_default().push(job.id);
            }
        }
        for (company, mut jobs) in bounded {
            jobs.sort_by_key(|w| w.level());
            own.entry(company)
                .or_default()
                .extend(jobs.into_iter().map(|w| w.id));
        }
        for (company, ids) in later {
            own.entry(company).or_default().extend(ids);
        }
    }
    own
}

/// A held order: set aside by its caller. It enters no choice, asks no decider, holds no capacity and uses none of
/// its company's share; its state says why it waits. A hold masks no cancel (read before this) and no expiry: a held
/// order whose `Until` passed before an attempt was made is given up, as the pass gives up any such order.
fn set_aside(
    call: &Call,
    batch: &mut Batch,
    report: &mut PassReport,
    (id, order, next): (Id, &OrderRow, u16),
    mut state: OrderStateRow,
    row: &SteerRow,
) -> Result<(), Refusal> {
    if next == 1 && matches!(order.wait, Wait::Until(until) if until <= call.cx.at) {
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
    Ready(Decision),
    Blocked(Vec<Blocker>),
    GiveUp(Name),
    Skip,
}

struct PassState<'a> {
    call: &'a Call<'a>,
    batch: Batch,
    report: PassReport,
    offers: Vec<(Id, OfferRow)>,
    caps: BTreeMap<String, Value>,
    running: BTreeMap<Id, u32>,
    capped: BTreeMap<String, u32>,
    options: (usize, usize),
    now: Moment,
    shares: Shares,
}

impl PassState<'_> {
    fn evaluate(&self, job: &Waiting) -> Result<FitOutcome, Refusal> {
        let blocked = job.before_fit(self.call, &self.caps, &self.capped);
        if !blocked.is_empty() {
            return Ok(FitOutcome::Blocked(blocked));
        }
        let Some(pinned) = self
            .call
            .row::<WorkloadRow>(&RowKey::by_id(kinds::WORKLOAD, job.order.workload))
        else {
            return Ok(FitOutcome::Skip);
        };
        let per_machine: Vec<Vec<Blocker>> = self
            .offers
            .iter()
            .map(|(machine, offer)| {
                super::place_exit::blockers(
                    self.call, job.id, &job.order, &pinned, *machine, offer, false,
                )
            })
            .collect::<Result<_, _>>()?;
        let candidates: Vec<(Id, &OfferRow)> = self
            .offers
            .iter()
            .zip(&per_machine)
            .filter(|(_, reasons)| reasons.is_empty())
            .map(|((machine, offer), _)| (*machine, offer))
            .collect();
        if let Some((_, rule)) = place::place(&job.order, &candidates, self.options.1) {
            return Ok(FitOutcome::Ready(rule));
        }
        // No machine fits now. An order that no offered machine can ever run, or that does not wait, is given
        // up. With no offer at all the order waits: a machine's offer is made again at its next pass.
        if (!per_machine.is_empty() && blocker::never_by_waiting(&per_machine))
            || job.order.wait == Wait::No
        {
            let why = per_machine
                .iter()
                .flatten()
                .next()
                .map_or(words::NO_MACHINE, |reason| reason.word.clone());
            return Ok(FitOutcome::GiveUp(why));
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
        Ok(FitOutcome::Blocked(blocked))
    }

    fn record_blocked(&mut self, job: &Waiting, mut blocked: Vec<Blocker>) -> Result<(), Refusal> {
        let earliest = blocker::earliest(&blocked);
        if let Some(row) = &job.steering {
            blocked = super::steer::with_blockers(blocked, row);
        }
        let waiting = OrderStateRow {
            state: OrderState::Open { blocked, earliest },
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

    fn commit_placement(
        &mut self,
        job: &Waiting,
        rule: Decision,
        ranked_decision: Decision,
    ) -> Result<(), Refusal> {
        let (id, n, order) = (job.id, job.next, &job.order);
        // An order whose limits name one machine has nothing to choose: no decider is asked.
        let placed = if order.limits.machines.len() == 1 {
            rule
        } else {
            decide(self.call, slots::PLACE, rule)
        };
        let split = self
            .offers
            .iter()
            .find(|(m, _)| m.to_hex() == placed.pick)
            .is_some_and(|(_, o)| o.facts.devices.len() > 1);
        let Some((machine, offer)) = self
            .offers
            .iter_mut()
            .find(|(machine, _)| machine.to_hex() == placed.pick)
        else {
            return Ok(());
        };
        let machine = *machine;
        let devices =
            fit::devices_for(&order.request, offer, &order.limits.devices).unwrap_or_default();
        let key = attempt_key(id, n);
        fit::hold(
            offer,
            &order.request,
            &devices,
            key,
            order
                .cutoff_ms
                .map(|ms| Moment(self.now.0.saturating_add(ms))),
        );
        let row = PlacementRow {
            machine,
            devices: devices.clone(),
            box_id: None,
            hold: None,
            key,
            ranked: ranked_decision,
            placed,
            at: self.now,
        };
        // The start's own check: the order is still open as this pass read it, and attempt n is its next one.
        let batch = std::mem::take(&mut self.batch)
            .expect(part(kinds::OPEN, id, &[]), Expected::Present)
            .expect(numbered(kinds::PLACEMENT, id, n), Expected::Absent);
        self.batch = batch.put(self.call.draft_beside(
            &RowKey::by_id(kinds::ORDER, id),
            numbered(kinds::PLACEMENT, id, n),
            &row,
        )?);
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
        Ok(())
    }

    fn process_single(
        &mut self,
        job: &Waiting,
        ranked: &[Id],
        position: usize,
        own_lines: &BTreeMap<Id, Vec<Id>>,
    ) -> Result<(), Refusal> {
        // Its `Until` time passed before an attempt was made: it is given up, whether it could run or not.
        if job.expired(self.now) {
            return self.record_give_up(job, words::WAIT_OVER);
        }
        match self.evaluate(job)? {
            FitOutcome::Ready(rule) => {
                let decision = choice(ranked, position, self.options.0, job, None, own_lines);
                self.commit_placement(job, rule, decision)
            }
            FitOutcome::GiveUp(why) => self.record_give_up(job, why),
            FitOutcome::Blocked(blocked) => self.record_blocked(job, blocked),
            FitOutcome::Skip => Ok(()),
        }
    }

    /// Pick and place the next eligible cohort job on `card`. Ineligible jobs at the front of any company's queue
    /// cannot become eligible later in this pass, so they are skipped and recorded without consuming share.
    fn step_card<'a>(
        &mut self,
        card: &CardKey,
        companies: &mut BTreeMap<Id, VecDeque<(u64, &'a Waiting)>>,
        ranked: &[Id],
        position: usize,
        own_lines: &BTreeMap<Id, Vec<Id>>,
    ) -> Result<(), Refusal> {
        let mut best: Option<((Weight, Moment, Id), Id, Decision)> = None;
        for (&company, queue) in companies.iter_mut() {
            while let Some(&(ms, job)) = queue.front() {
                match self.evaluate(job)? {
                    FitOutcome::Ready(rule) => {
                        let weight = self.shares.candidate(card, company, ms);
                        let key = (weight, job.order.placed_at, job.id);
                        if best.as_ref().is_none_or(|(b, ..)| key < *b) {
                            best = Some((key, company, rule));
                        }
                        break;
                    }
                    FitOutcome::GiveUp(why) => {
                        queue.pop_front();
                        self.record_give_up(job, why)?;
                    }
                    FitOutcome::Blocked(blocked) => {
                        queue.pop_front();
                        self.record_blocked(job, blocked)?;
                    }
                    FitOutcome::Skip => {
                        queue.pop_front();
                    }
                }
            }
        }
        if let Some(((weight, ..), company, rule)) = best
            && let Some((_, job)) = companies.get_mut(&company).and_then(VecDeque::pop_front)
        {
            let decision = choice(
                ranked,
                position,
                self.options.0,
                job,
                Some(weight),
                own_lines,
            );
            self.commit_placement(job, rule, decision)?;
        }
        Ok(())
    }

    fn process_cohort_class(
        &mut self,
        chunk: &[Id],
        base: usize,
        ranked: &[Id],
        by_id: &BTreeMap<Id, &Waiting>,
        own_lines: &BTreeMap<Id, Vec<Id>>,
    ) -> Result<(), Refusal> {
        enum Slot {
            Other(Id),
            Card(CardKey),
            Later(Id),
        }
        let mut cards: BTreeMap<CardKey, BTreeMap<Id, Vec<(u64, &Waiting)>>> = BTreeMap::new();
        let mut bounded_cards: VecDeque<CardKey> = VecDeque::new();
        let mut later: VecDeque<Id> = VecDeque::new();
        let mut enrolled_mask: Vec<bool> = Vec::with_capacity(chunk.len());
        for &id in chunk {
            let job = by_id[&id];
            if !job.expired(self.now)
                && let Some(company) = job.company
            {
                enrolled_mask.push(true);
                if let Some((card, ms)) = card_bounds(&job.order, &self.offers) {
                    bounded_cards.push_back(card.clone());
                    cards
                        .entry(card)
                        .or_default()
                        .entry(company)
                        .or_default()
                        .push((ms, job));
                } else {
                    later.push_back(id);
                }
            } else {
                enrolled_mask.push(false);
            }
        }
        // Stable level then prior RANK order within each company on each card.
        let mut queues: BTreeMap<CardKey, BTreeMap<Id, VecDeque<(u64, &Waiting)>>> =
            BTreeMap::new();
        for (card, by_company) in cards {
            let mut per_company = BTreeMap::new();
            for (company, mut jobs) in by_company {
                jobs.sort_by_key(|(_, w)| w.level());
                per_company.insert(company, VecDeque::from(jobs));
            }
            queues.insert(card, per_company);
        }
        let slots: Vec<Slot> = chunk
            .iter()
            .zip(enrolled_mask)
            .map(|(&id, enrolled)| {
                if !enrolled {
                    Slot::Other(id)
                } else if let Some(card) = bounded_cards.pop_front() {
                    Slot::Card(card)
                } else {
                    Slot::Later(later.pop_front().expect("one slot per enrolled order"))
                }
            })
            .collect();
        for (offset, slot) in slots.into_iter().enumerate() {
            let position = base + offset;
            match slot {
                Slot::Other(id) | Slot::Later(id) => {
                    self.process_single(by_id[&id], ranked, position, own_lines)?;
                }
                Slot::Card(card) => {
                    if let Some(companies) = queues.get_mut(&card) {
                        self.step_card(&card, companies, ranked, position, own_lines)?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// `gpu.loop.place`: reads the open orders, the offers and the attempts; writes each order's state and its next
/// placement. One pass ends before the next begins: the job fires again only after this act.
pub(super) fn pass(call: &Call) -> Result<Answer, Refusal> {
    let now = call.cx.at;
    let retry = RetryPolicy::of_setting(call.setting(&keys::RETRY).unwrap_or(&Value::Absent));
    let offers = call.offers();
    let window_ms = call.window_ms();
    let worlds = worlds(call);
    let mut state = PassState {
        call,
        batch: Batch::new(),
        report: PassReport::default(),
        offers,
        caps: call
            .setting(&keys::CAPS)
            .and_then(Value::as_map)
            .cloned()
            .unwrap_or_default(),
        running: BTreeMap::new(),
        capped: BTreeMap::new(),
        options: (
            call.setting_int(&keys::RANK_OPTIONS_MAX, 8) as usize,
            call.setting_int(&keys::PLACE_OPTIONS_MAX, 6) as usize,
        ),
        now,
        shares: Shares::default(),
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
        let company = company(call, &worlds, id, &order);
        let last_placement = call.placements(id).pop();
        let last = last_placement.as_ref().map(|(n, _)| *n);
        let cancelled = call
            .row::<CancelRow>(&part(kinds::CANCEL, id, &[]))
            .is_some();
        if let Some((n, placement)) = last_placement {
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
            match call
                .attempts(id)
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
                // An unconfirmed end: the order waits for it, and no attempt is placed again.
                Some(attempt) if attempt.phase == AttemptPhase::Unconfirmed => {
                    let blocked = vec![Blocker {
                        word: words::ATTEMPT_UNCONFIRMED,
                        machine: Some(attempt.machine),
                        key: Some(keys::WRITE_OFF_WAIT_MS),
                        clears_at: None,
                    }];
                    write_state(
                        call,
                        &mut state.batch,
                        id,
                        OrderStateRow {
                            state: OrderState::Open {
                                blocked,
                                earliest: None,
                            },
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
                        let Some(pinned) = call
                            .row::<WorkloadRow>(&RowKey::by_id(kinds::WORKLOAD, order.workload))
                        else {
                            continue;
                        };
                        let (pick, _) = after_rule(
                            &order,
                            &pinned.pin,
                            &end,
                            &order_state.tries_by_cause,
                            &retry,
                            now,
                        );
                        *order_state
                            .tries_by_cause
                            .entry(end.cause.as_str().to_string())
                            .or_default() += 1;
                        let closed = match pick {
                            AfterPick::Done => Some(OrderState::Done),
                            AfterPick::GiveUp => Some(OrderState::GivenUp {
                                why: end.cause.clone(),
                            }),
                            AfterPick::RetryNow => None,
                            AfterPick::RetryAt(at) => {
                                order_state.retry_not_before = Some(at);
                                None
                            }
                        };
                        if let Some(closed) = closed {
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
                        continue;
                    }
                },
                // Placed and not yet taken by its machine: the attempt is open. After the start window the placing
                // side writes it UNCONFIRMED, only while no machine wrote one: it has no word of the machine, which
                // may have launched the key and not yet brought its row. "Never started" is the serving machine's
                // word alone; until then the order waits, and a cancel or the Owner's write-off is its way out.
                None => {
                    if let Some(row) = expired_placement(&placement, n, now, window_ms) {
                        let attempt_key = numbered(kinds::ATTEMPT, id, n);
                        let batch = std::mem::take(&mut state.batch);
                        state.batch = batch.expect(attempt_key.clone(), Expected::Absent).put(
                            call.draft_beside(&RowKey::by_id(kinds::ORDER, id), attempt_key, &row)?,
                        );
                    }
                    count_active(&order);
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
        // Both writes compare revisions: this batch expects the side row as this pass read it,
        // and a steer's batch expects the order's state as it read it. A steer and a pass made
        // from the same read never both land.
        let steer_key = part(kinds::STEER, id, &[]);
        state.batch = call.expect_as_read(std::mem::take(&mut state.batch), steer_key.clone());
        let steering = call.row::<SteerRow>(&steer_key);
        if let Some(row) = steering.as_ref().filter(|row| row.held) {
            let job = (id, &order, last.map_or(1, |n| n + 1));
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
            company,
            steering,
        });
    }
    let ranked = rank::rank(
        &waiting.iter().map(|w| (w.id, &w.order)).collect::<Vec<_>>(),
        &state.running,
    );
    let by_id: BTreeMap<Id, &Waiting> = waiting.iter().map(|w| (w.id, w)).collect();
    if worlds.is_empty() {
        let own_lines = BTreeMap::new();
        for (position, id) in ranked.iter().enumerate() {
            if let Some(&job) = by_id.get(id) {
                state.process_single(job, &ranked, position, &own_lines)?;
            }
        }
    } else {
        let own_lines = build_own_lines(&ranked, &by_id, &state.offers, now);
        let mut base = 0;
        for chunk in ranked.chunk_by(|a, b| by_id[a].order.class == by_id[b].order.class) {
            state.process_cohort_class(chunk, base, &ranked, &by_id, &own_lines)?;
            base += chunk.len();
        }
    }
    boxes_looked_up(call, &mut state.batch, now)?;
    Ok(Answer {
        batch: state.batch,
        ..answer(&state.report)
    })
}

/// Every box that is neither gone nor lost: one that may be let go (the one rule of `gpu.box.let_go`) is let go
/// with ONE request at its provider, through the port as the rent went; any other is looked up, and a box that is
/// letting go and that its provider still has is asked again (after the wait of `gpu.rent.down_again_after_ms`, or
/// at once on the word `gpu.rent_delete_failed`; while the mark of a held request stands, neither). Of a look-up: a box that was asked for and is up is written up with its resource; a box the provider took away, or has
/// none of under the key, is lost. What the provider cannot tell changes nothing: the box stays as it is and is
/// asked again at the next pass. A let-go whose fill is held for an ask (a provider's entry that asks) does not
/// stop the pass, which places the orders of the whole vault: the box is written letting go, the held request is
/// kept by this act that ends done, and the look-up of a later pass reads what became of the box; the loop asks
/// again only as said above, each time under the same rule of asking. The act that is told "held" writes the mark's
/// row beside the box (`gpu.box_down`) and never the box's own row, which the held request is bound to.
fn boxes_looked_up(call: &Call, batch: &mut Batch, now: Moment) -> Result<(), Refusal> {
    for (key, row) in call.rows::<BoxRow>(&kinds::BOX, &[]) {
        let Some(box_id) = Id::from_stored(&key) else {
            continue;
        };
        // A lost box is looked at once more only when the Owner wrote it off for a word that then came as "sent":
        // its let-go is owed.
        if row.state == BoxState::Gone
            || (row.state == BoxState::Lost && !(row.let_go_owed && row.up_told == Some(true)))
        {
            continue;
        }
        let row_key = RowKey::by_id(kinds::BOX, box_id);
        let owed = row.let_go_owed
            || (row.state != BoxState::LettingGo && super::renting::may_be_let_go(call, &row));
        // Every call of the port for a box names the place where the box's row stands, as the request to take it
        // down does: its provider keeps the account and its own row of the box there.
        let look_up = |batch, row| super::place_exit::look_up(call, batch, box_id, row);
        let after = match (row.up_told, row.state) {
            // A create told "not confirmed" may have made a box: its provider is asked what it shows under the key,
            // with the word left out, so that it answers on what it shows and never "gone" by silence. A box it shows
            // is up and its create was sent: the next pass sends an owed let-go. Any other answer tells nothing, and
            // the box stays for the Owner's write-off after the wait.
            (None, BoxState::CreateNotKnown) => match look_up(batch, &row)? {
                Some(RentState::Up {
                    resource, machine, ..
                }) => BoxRow {
                    state: BoxState::Up,
                    resource: Some(resource),
                    machine,
                    up_told: Some(true),
                    let_go_owed: owed,
                    ..row.clone()
                },
                _ => BoxRow {
                    let_go_owed: owed,
                    ..row.clone()
                },
            },
            // The word on the create has not come: no request to take the box down is sent, since "gone" or "not there"
            // before the create left is no proof, and the create could leave afterwards. A positive Up answer from the
            // provider proves the box exists and reads its observer and term.
            // The create was never sent: no box was made, there is nothing to take down, and the box is gone.
            (Some(false), _) => BoxRow {
                state: BoxState::Gone,
                let_go_owed: false,
                ..row.clone()
            },
            (
                None,
                BoxState::Asked
                | BoxState::UpNotTold
                | BoxState::Stopped
                | BoxState::LettingGo
                | BoxState::Gone
                | BoxState::Lost,
            ) => super::place_exit::pending_box(call, batch, box_id, &row, owed, now)?,
            (Some(true), _) | (None, BoxState::Up) => {
                // The word came late (or the create itself answered Up): the box is confirmed at its provider.
                let row = BoxRow {
                    up_told: Some(true),
                    state: if matches!(row.state, BoxState::UpNotTold | BoxState::CreateNotKnown) {
                        BoxState::Asked
                    } else {
                        row.state
                    },
                    ..row.clone()
                };
                // A request of the box that is held for an ask is marked beside it (`gpu.box_down`): the box is then
                // read as letting go, and its own row is left as it stands, since the held request is bound to it.
                let held: Option<BoxDownRow> = call.row(&super::renting::down_key(box_id));
                let state = if held.is_some() {
                    BoxState::LettingGo
                } else {
                    row.state
                };
                // The mark STANDS for the wait of the Setting, counted from its `at`, and no longer, whatever became
                // of the held request (the Owner said no, never answered, or said yes and the request did not take
                // with no word from the provider): a mark never stands for good.
                let wait_ms = call.setting_int(
                    &keys::RENT_DOWN_AGAIN_AFTER_MS,
                    crate::declaration::defaults::RENT_DOWN_AGAIN_AFTER_MS,
                );
                let marked = held.is_some_and(|mark| now.0 < mark.at.0.saturating_add(wait_ms));
                let down = |batch: &mut Batch, row: &BoxRow| -> Result<Option<BoxRow>, Refusal> {
                    match super::place_exit::try_down(call, batch, box_id, row, now)? {
                        super::place_exit::DownStep::Sent(sent) => Ok(Some(sent)),
                        _ => Ok(None),
                    }
                };
                let taken = if owed && state != BoxState::LettingGo {
                    match super::place_exit::try_down(call, batch, box_id, &row, now)? {
                        super::place_exit::DownStep::Sent(sent) => Some(sent),
                        super::place_exit::DownStep::Held => continue,
                        super::place_exit::DownStep::Unavailable => None,
                    }
                } else {
                    None
                };
                if let Some(sent) = taken {
                    sent
                } else {
                    let Some(told) = look_up(batch, &row)? else {
                        continue;
                    };
                    // A box that is letting go and that its provider still has is asked to go AGAIN: at once on the
                    // provider's word that its last delete failed; after the wait of the Setting, counted from the
                    // last request, when it shows the box up or stopped with its disk kept (a delete may still run
                    // inside that wait). Each request is counted on the row and goes as the first went. No count of
                    // requests settles the box: only the provider's "gone" does.
                    // ONE standing ask for a box: while a mark stands NOTHING is sent, on the word as well (the held
                    // request may have left on the Owner's yes and failed: it waits for the mark's end like any
                    // other). Past the mark's wait ONE new request is sent; held again, its mark replaces the old
                    // one in the same batch, so the loop asks once in each wait and a box never bills on unasked.
                    let letting_go = state == BoxState::LettingGo;
                    let waited = row
                        .down_at
                        .is_none_or(|at| now.0 >= at.0.saturating_add(wait_ms));
                    // Some providers identify the observer only on a later Up. Never touch the
                    // box row while a held take-down mark stands; look_up keeps it beside the term.
                    let row = with_observer(row, &told, held.is_some());
                    match told {
                        RentState::Up { .. } if matches!(state, BoxState::Asked | BoxState::Up) => {
                            BoxRow {
                                state: BoxState::Up,
                                ..row
                            }
                        }
                        RentState::Gone { .. } => BoxRow {
                            state: BoxState::Gone,
                            ..row
                        },
                        RentState::Refused { word }
                            if letting_go && word == words::RENT_DELETE_FAILED && marked =>
                        {
                            continue;
                        }
                        RentState::Up { .. } | RentState::TakenAway
                            if letting_go && held.is_some() && (marked || !waited) =>
                        {
                            continue;
                        }
                        RentState::Up { .. } | RentState::TakenAway if letting_go && !waited => row,
                        RentState::Refused { word }
                            if letting_go && word == words::RENT_DELETE_FAILED =>
                        {
                            match down(batch, &row)? {
                                Some(sent) => sent,
                                None => continue,
                            }
                        }
                        RentState::Up { .. } | RentState::TakenAway if letting_go => {
                            match down(batch, &row)? {
                                Some(sent) => sent,
                                None => continue,
                            }
                        }
                        // "Not there" once is no proof for a box whose request's outcome is not known: the request may
                        // land later and bill to its end. Such a box is asked again until the end it was asked with
                        // has passed.
                        RentState::NotThere if state == BoxState::Asked && now < row.ends_at => row,
                        RentState::TakenAway | RentState::NotThere | RentState::Refused { .. } => {
                            BoxRow {
                                state: BoxState::Lost,
                                ..row
                            }
                        }
                        _ if held.is_some() => continue,
                        _ => row,
                    }
                }
            }
        };
        if after == row {
            continue;
        }
        // A written box takes the mark of its held request away: that request leaves no more.
        *batch = super::renting::down_mark_gone(
            call,
            call.put_as_read(
                std::mem::take(batch),
                call.draft_beside(&row_key, row_key.clone(), &after)?,
            ),
            box_id,
        );
    }
    Ok(())
}

fn with_observer(row: BoxRow, told: &RentState, held: bool) -> BoxRow {
    match told {
        RentState::Up {
            resource, machine, ..
        } if !held => BoxRow {
            resource: row.resource.or_else(|| Some(resource.clone())),
            machine: row.machine.or(*machine),
            ..row
        },
        _ => row,
    }
}

/// The order waits for an attempt whose end was not confirmed.
pub(super) fn waits_unconfirmed(state: &OrderState) -> bool {
    matches!(state, OrderState::Open { blocked, .. } if blocked.iter().any(|reason| reason.word == words::ATTEMPT_UNCONFIRMED))
}

/// The decision of a slot: the default rule's, unless a decider is named and picks one of the rule's options.
fn decide(call: &Call, slot: Name, rule: Decision) -> Decision {
    let policy = SlotPolicy::of_settings(&call.cx.settings);
    let (Some(filler), Some(ask)) = (policy.filled_by.clone(), ask_for(slot, &rule, &[], &policy))
    else {
        return rule;
    };
    let reply: Option<SlotAnswer> = call
        .ask_port(ports::DECIDE, ports::DECIDE_CHOOSE, &filler, &ask, None)
        .ok();
    decided(&ask, rule, reply.as_ref(), &filler)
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
    *batch = std::mem::take(batch).delete(part(kinds::OPEN, id, &[]));
    report.closed.push(id);
    Ok(())
}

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
