//! The pool's cards and the jobs booked on them, as one act reads them.

use super::super::super::body::{call_fact, parted};
use super::law::{Fit, Offer, Sight, Waiter, fits, share_out};
use super::*;
use crate::blocker;
use crate::forms::{OrderRow, SteerRow};
use core_pack_api::gate_facts::{self, MeterSettlementAnswer, MeterSettlementRequest};
use pool::Assignment;
use std::collections::BTreeMap;

/// A card of the pool and what is on it, for the place that reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardSeen {
    pub card: Id,
    pub account: Account,
    pub kind: Name,
    /// The pool holds it for whoever has the turn. Else it is the runtime of one booker.
    pub held: bool,
    /// Its runtime ends no later than this.
    pub until: Moment,
    /// Until when a lane has it for itself.
    pub claimed_until: Option<Moment>,
    /// That lane, when it lies inside the place of the read.
    pub lane: Option<Place>,
    /// A job has it, now or next.
    pub taken: bool,
}

/// One booking, as those at its place read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookingSeen {
    pub order: Id,
    pub booking: Booking,
    pub standing: Standing,
    pub withdrawn: Option<Withdrawal>,
}

/// A runtime attached now.
struct Card {
    assignment: Assignment,
    held: bool,
    claim: Option<(Place, Claim)>,
}

impl Card {
    fn id(&self) -> Id {
        self.assignment.intent.id
    }

    fn account(&self) -> &Account {
        &self.assignment.intent.choice.account
    }

    /// The provider was asked for the runtime until this moment.
    fn ends_at(&self) -> Moment {
        let intent = &self.assignment.intent;
        after(intent.at, intent.choice.run_ms)
    }

    fn rate(&self) -> Rate {
        rate_of(&self.assignment)
    }
}

fn rate_of(assignment: &Assignment) -> Rate {
    let choice = &assignment.intent.choice;
    Rate {
        account: choice.account.clone(),
        kind: choice.kind.clone(),
        unit: choice.unit.clone(),
        quantum_ms: choice.quantum_ms,
        units: choice.units,
    }
}

#[derive(Clone)]
pub(super) struct One {
    pub order: Id,
    pub place: Place,
    pub booking: Booking,
    pub standing: Standing,
}

pub(super) struct Floor {
    now: Moment,
    /// In the order their runtimes came.
    cards: Vec<Card>,
    /// The one that was booked first, first.
    pub bookings: Vec<One>,
    withdrawals: BTreeMap<Id, Withdrawal>,
    /// The companies whose files may go to an account.
    data: BTreeMap<String, Vec<Id>>,
    share_ms: u64,
}

/// What became of the pool's last ask for a direct booking.
enum Own {
    Open,
    Here(Assignment),
    Gone,
}

/// The stop its people asked for: they withdrew the job or cancelled its order, in the strongest way they said.
pub(super) fn stop_of(c: &Call, order: Id) -> Result<Option<StopKind>, Refusal> {
    let has = |key: RowKey| c.view.get(&key).is_some();
    let closed = has(RowKey::by_id(kinds::ORDER, order)) && !has(part(kinds::OPEN, order, &[]));
    let gracefully = closed || has(withdrawn_key(order));
    let cancel: Option<CancelRow> = stored(c, &part(kinds::CANCEL, order, &[]))?;
    let asked = cancel.map(|row| row.kind);
    Ok(asked.max(gracefully.then_some(StopKind::Graceful)))
}

/// The stop the worker of a job is asked for while it runs: the one its people want, or a graceful one when its time
/// is over.
pub(super) fn stop_due(
    c: &Call,
    order: Id,
    standing: &Standing,
) -> Result<Option<StopKind>, Refusal> {
    let late = standing.run().is_some_and(|run| run.until <= c.cx.at);
    Ok(stop_of(c, order)?.max(late.then_some(StopKind::Graceful)))
}

/// Why nothing of the job starts any more.
fn over(c: &Call, order: Id) -> Result<Option<NotStarted>, Refusal> {
    if stop_of(c, order)?.is_some() {
        return Ok(Some(NotStarted::Withdrawn));
    }
    let gone = pinned(c, order)?.is_some_and(|(_, row)| row.withdrawn);
    Ok(gone.then_some(NotStarted::WorkloadWithdrawn))
}

/// Why the order itself may not run now: it is not placed, it follows another, it is held, or its lead's terms put it
/// off.
fn order_waits(c: &Call, order: Id) -> Result<Vec<Blocker>, Refusal> {
    let row: Option<OrderRow> = stored(c, &RowKey::by_id(kinds::ORDER, order))?;
    let Some(row) = row else {
        return Ok(vec![blocker::because(NOT_PLACED, None)]);
    };
    let mut why = Vec::new();
    if let Some(before) = row.after {
        let state: Option<OrderStateRow> = stored(c, &part(kinds::ORDER_STATE, before, &[]))?;
        if state.is_none_or(|row| row.state != OrderState::Done) {
            why.push(blocker::because(words::AFTER_ORDER, None));
        }
    }
    let steer: Option<SteerRow> = stored(c, &part(kinds::STEER, order, &[]))?;
    if steer.is_some_and(|steer| steer.held) {
        why.push(blocker::because(words::ORDER_HELD, None));
    }
    why.extend(Terms::anywhere(c, order).and_then(|terms| terms.closed(c)));
    Ok(why)
}

impl Floor {
    pub fn load(c: &Call) -> Result<Floor, Refusal> {
        let now = c.cx.at;
        let mut claims: BTreeMap<Id, (Place, Claim)> = BTreeMap::new();
        for (_, row) in c.view.scan(&CLAIMED, &[]) {
            let claim: Claim = decode(&row)?;
            if now < claim.until {
                claims.insert(claim.card, (row.place, claim));
            }
        }
        let mut cards = Vec::new();
        for id in pool::all::<pool::Gate>(c, &pool::ACCOUNT)?
            .into_iter()
            .flat_map(|gate| gate.live)
        {
            let assignment: Option<Assignment> = stored(c, &RowKey::by_id(pool::ASSIGNMENT, id))?;
            let Some(assignment) = assignment.filter(|one| !one.letting_go) else {
                continue;
            };
            let want = RowKey::by_id(pool::WANT, assignment.intent.choice.want);
            cards.push(Card {
                held: stored::<Want>(c, &want)?.is_some_and(|want| want.ask.kept),
                claim: claims.remove(&id),
                assignment,
            });
        }
        cards.sort_by_key(|card| (card.assignment.at, card.id()));
        let mut bookings = Vec::new();
        let mut withdrawals = BTreeMap::new();
        for (key, row) in c.view.scan(&BOOKING, &[]) {
            let Some((order, _)) = parted(&key) else {
                continue;
            };
            if let Some(withdrawal) = stored(c, &withdrawn_key(order))? {
                withdrawals.insert(order, withdrawal);
            }
            bookings.push(One {
                order,
                place: row.place,
                booking: decode(&row)?,
                standing: stored(c, &standing_key(order))?.unwrap_or_default(),
            });
        }
        bookings.sort_by_key(|one| (one.booking.at, one.order));
        let ids = |list: &Value| {
            let texts = list.as_list().unwrap_or_default().iter();
            texts.filter_map(|id| pool::id_of(id.as_text()?)).collect()
        };
        let data = c.setting(&DATA).and_then(Value::as_map).into_iter();
        Ok(Floor {
            now,
            cards,
            bookings,
            withdrawals,
            data: data
                .flatten()
                .map(|(at, list)| (at.clone(), ids(list)))
                .collect(),
            share_ms: c.setting_int(&SHARE_MS, defaults::SHARE_MS),
        })
    }

    /// The booking of the order, at this very place.
    pub fn at(&self, order: Id, place: &Place) -> Result<One, Refusal> {
        let mut here = self.bookings.iter();
        here.find(|one| one.order == order && one.place == *place)
            .cloned()
            .ok_or_else(no_such_booking)
    }

    pub fn replace(&mut self, one: One) {
        if let Some(old) = self.bookings.iter_mut().find(|old| old.order == one.order) {
            *old = one;
        }
    }

    fn card(&self, id: Id) -> Option<&Card> {
        self.cards.iter().find(|card| card.id() == id)
    }

    /// Until when the pool holds the card, when it holds it for whoever has the turn.
    pub fn held_until(&self, card: Id) -> Option<Moment> {
        let card = self.card(card).filter(|card| card.held)?;
        Some(card.ends_at()).filter(|until| self.now < *until)
    }

    /// The jobs that have the card: queued there, running, or with files to bring home.
    fn on(&self, card: Id) -> impl Iterator<Item = &One> {
        let here = move |one: &&One| one.standing.card() == Some(card) && !one.standing.is_over();
        self.bookings.iter().filter(here)
    }

    pub fn is_taken(&self, card: Id) -> bool {
        let claimed = self.card(card).is_some_and(|card| card.claim.is_some());
        claimed || self.on(card).next().is_some()
    }

    /// Whether a claim of the lane `place` lies in stands on the card for `ms` from now.
    pub fn claimed_for(&self, card: Id, place: &Place, ms: u64) -> bool {
        self.card(card).is_some_and(|card| {
            let long = |claim: &Claim| after(self.now, ms) <= claim.until.min(card.ends_at());
            let claim = card.claim.as_ref();
            card.held && claim.is_some_and(|(lane, claim)| place.is_inside(lane) && long(claim))
        })
    }

    fn data_may_go(&self, account: &Account, place: &Place) -> bool {
        let companies = self.data.get(&account.text());
        companies.is_some_and(|companies| companies.contains(&place.world))
    }

    fn no_leave(&self, account: &Account, place: &Place) -> Option<Blocker> {
        let because = blocker::because(NO_DATA_GRANT, None);
        (!self.data_may_go(account, place)).then_some(Blocker {
            key: Some(DATA),
            ..because
        })
    }

    /// Whether the card it is queued on would still do: attached, with time enough, and claimed by its lane when it
    /// came by a claim.
    fn still_does(&self, one: &One, id: Id) -> bool {
        let work_ms = one.booking.work_ms;
        match one.booking.how {
            How::Named { .. } => self.claimed_for(id, &one.place, work_ms),
            _ => self
                .card(id)
                .is_some_and(|card| after(self.now, work_ms) <= card.ends_at()),
        }
    }

    pub fn sight(&self, c: &Call, one: &One) -> Result<Sight, Refusal> {
        let at = one.standing.card();
        let waits = one.standing.stage == Stage::Waiting;
        Ok(Sight {
            now: self.now,
            over: over(c, one.order)?,
            offer: match waits {
                true => self.offer(c, one)?,
                false => Offer::Wait(Vec::new()),
            },
            card_stands: at.is_some_and(|card| self.still_does(one, card)),
            attached: at.is_some_and(|card| self.card(card).is_some()),
        })
    }

    fn offer(&self, c: &Call, one: &One) -> Result<Offer, Refusal> {
        let held = |mut why: Vec<Blocker>, account: Option<&Account>| {
            why.extend(account.and_then(|account| self.no_leave(account, &one.place)));
            why
        };
        let waits = order_waits(c, one.order)?;
        match &one.booking.how {
            How::Direct { account, .. } => {
                let last = self.own(c, one, one.standing.asks)?;
                match last {
                    // A runtime that came is its own, whatever the order waits for: the start looks at that.
                    Some(Own::Here(there)) if !one.standing.has_missed(there.intent.id) => {
                        return Ok(Offer::Card(there.intent.id));
                    }
                    Some(Own::Open) => {
                        return Ok(Offer::Wait(vec![blocker::because(NO_CARD, None)]));
                    }
                    Some(_) if !one.booking.waits || one.standing.is_unserved() => {
                        return Ok(Offer::Never(NotStarted::NoRuntime));
                    }
                    _ => {}
                }
                // Nothing is asked, and no unit is held, for a job that could not start.
                let why = held(waits, Some(account));
                Ok(if why.is_empty() {
                    Offer::Ask
                } else {
                    Offer::Wait(why)
                })
            }
            How::Named { card } => {
                if !self.claimed_for(*card, &one.place, one.booking.work_ms) {
                    return Ok(Offer::Never(NotStarted::NoClaim));
                }
                let why = held(waits, self.card(*card).map(Card::account));
                Ok(if why.is_empty() {
                    Offer::Card(*card)
                } else {
                    Offer::Wait(why)
                })
            }
            How::Shared { .. } if !waits.is_empty() => Ok(Offer::Wait(waits)),
            How::Shared { kinds, .. } => {
                if let Some(card) = self.turns(c)?.get(&one.order) {
                    return Ok(Offer::Card(*card));
                }
                let does =
                    |card: &&Card| card.held && kinds.contains(&card.assignment.intent.choice.kind);
                let mut cards = self.cards.iter().filter(does);
                let no_leave = cards.find_map(|card| self.no_leave(card.account(), &one.place));
                let no_card = blocker::because(NO_CARD, None);
                Ok(Offer::Wait([no_card].into_iter().chain(no_leave).collect()))
            }
        }
    }

    /// The card each job that waits for its company's turn has now, if it has the turn.
    fn turns(&self, c: &Call) -> Result<BTreeMap<Id, Id>, Refusal> {
        let is_free = |card: &&Card| card.held && !self.is_taken(card.id());
        let free: Vec<&Card> = self.cards.iter().filter(is_free).collect();
        let mut waiters = Vec::new();
        let mut had: BTreeMap<Id, u64> = BTreeMap::new();
        for one in &self.bookings {
            let How::Shared { kinds, .. } = &one.booking.how else {
                continue;
            };
            let time = had.entry(one.place.world).or_default();
            *time = time.saturating_add(self.time_of(one));
            let waits = one.standing.stage == Stage::Waiting && self.now < one.booking.until;
            if !waits || over(c, one.order)?.is_some() || !order_waits(c, one.order)?.is_empty() {
                continue;
            }
            let run_ms = one.booking.run_ms;
            let does = |card: &&&Card| {
                kinds.contains(&card.assignment.intent.choice.kind)
                    && after(self.now, run_ms) <= card.ends_at()
                    && self.data_may_go(card.account(), &one.place)
                    && !one.standing.rests_from(card.id(), self.now)
            };
            waiters.push(Waiter {
                order: one.order,
                company: one.place.world,
                at: one.booking.at,
                run_ms,
                fits: free.iter().filter(does).map(|card| card.id()).collect(),
            });
        }
        let free: Vec<Id> = free.into_iter().map(Card::id).collect();
        Ok(share_out(&free, &waiters, had))
    }

    /// The time of the pool's cards that counts for a job: what it was promised while it has one, and what it held
    /// for as long as that is remembered.
    fn time_of(&self, one: &One) -> u64 {
        match &one.standing.stage {
            Stage::Waiting => 0,
            Stage::Queued { .. } | Stage::Started(_) | Stage::Returning { .. } => {
                one.booking.run_ms
            }
            Stage::Over { at, outcome } => match outcome {
                Outcome::Ran { held_ms, .. } if self.now < after(*at, self.share_ms) => *held_ms,
                _ => 0,
            },
        }
    }

    /// What became of the `n`th ask of a direct booking. None: it was never made.
    fn own(&self, c: &Call, one: &One, n: u32) -> Result<Option<Own>, Refusal> {
        if n == 0 {
            return Ok(None);
        }
        let started = RowKey::by_id(pool::STARTED, want_id(one.order, n));
        let Some(intent): Option<Id> = stored(c, &started)? else {
            return Ok(Some(Own::Open));
        };
        let assignment: Option<Assignment> = stored(c, &RowKey::by_id(pool::ASSIGNMENT, intent))?;
        let refused = c.view.get(&RowKey::by_id(pool::REFUSAL, intent)).is_some();
        Ok(Some(match assignment {
            Some(there) if there.ended.is_none() && !there.letting_go => Own::Here(there),
            Some(_) => Own::Gone,
            None if refused => Own::Gone,
            // The provider's answer is not known: it is looked up, and nothing is asked again before it is.
            None => Own::Open,
        }))
    }

    /// Every runtime the pool was given for a direct booking.
    fn runtimes(&self, c: &Call, one: &One) -> Result<Vec<Assignment>, Refusal> {
        let mut out = Vec::new();
        for n in 1..=one.standing.asks {
            let started = RowKey::by_id(pool::STARTED, want_id(one.order, n));
            if let Some(intent) = stored::<Id>(c, &started)? {
                out.extend(stored(c, &RowKey::by_id(pool::ASSIGNMENT, intent))?);
            }
        }
        Ok(out)
    }

    /// The want of a booking that needs no runtime any more, dropped, while the pool has not asked for it.
    pub fn idle_want(&self, c: &Call, one: &One) -> Result<Option<(RowKey, Want)>, Refusal> {
        let last = want_id(one.order, one.standing.asks);
        let asked = c.view.get(&RowKey::by_id(pool::STARTED, last)).is_some();
        if !one.standing.is_over() || asked {
            return Ok(None);
        }
        let key = RowKey::by_id(pool::WANT, last);
        let want: Option<Want> = stored(c, &key)?;
        Ok(want.filter(|want| !want.dropped).map(|mut want| {
            want.dropped = true;
            (key, want)
        }))
    }

    fn owed<'a>(&self, one: &'a One, runtimes: &'a [Assignment]) -> Vec<&'a Assignment> {
        let known = |card: Id| {
            one.standing
                .charges
                .iter()
                .any(|charge| charge.card == card)
        };
        let settled = runtimes.iter().filter(|there| there.charged.is_some());
        settled.filter(|there| !known(there.intent.id)).collect()
    }

    /// The charges of its own runtimes that are not written down yet, as the issuer itself settled them.
    pub fn settled(&self, c: &Call, one: &One) -> Result<Vec<Charge>, Refusal> {
        let runtimes = self.runtimes(c, one)?;
        let mut out = Vec::new();
        for there in self.owed(one, &runtimes) {
            let card = there.intent.id;
            let told = call_fact::<_, MeterSettlementAnswer>(
                c,
                gate_facts::METER_SETTLEMENT,
                &MeterSettlementRequest { effect: card },
            )?
            .settlement;
            if let Some(end) = told.and_then(|told| told.settled) {
                out.push(Charge {
                    card,
                    rate: rate_of(there),
                    held_ms: end.empty.0.saturating_sub(end.start.0),
                    charged: end.charged,
                    evidence: end.evidence,
                    receipt: end.receipt,
                });
            }
        }
        Ok(out)
    }

    /// Whether it is next on its card: nothing runs there or waits for its files, and no job was queued before it. One
    /// that was not started there a short while ago lets the others pass.
    fn is_first(&self, one: &One) -> bool {
        let Stage::Queued { card } = one.standing.stage else {
            return false;
        };
        let first = self.on(card).min_by_key(|other| {
            let queued = matches!(other.standing.stage, Stage::Queued { .. });
            let rests = other.standing.rests_from(card, self.now);
            (queued, rests, other.booking.at, other.order)
        });
        first.is_some_and(|first| first.order == one.order)
    }

    pub fn may_start(&self, c: &Call, one: &One, card: Id) -> Result<bool, Refusal> {
        Ok(self.is_first(one)
            && one.standing.card() == Some(card)
            && self.now < one.booking.until
            && self.still_does(one, card)
            && over(c, one.order)?.is_none())
    }

    pub fn next(&self, c: &Call, one: &One) -> Result<Next, Refusal> {
        let sight = self.sight(c, one)?;
        let mut then = one.standing.clone();
        then.turn(&one.booking, &sight, Word::Look)?;
        let runtimes = self.runtimes(c, one)?;
        let moves = then != one.standing
            || !self.owed(one, &runtimes).is_empty()
            || self.idle_want(c, one)?.is_some();
        let attached = runtimes
            .iter()
            .filter(|there| there.ended.is_none() && !there.letting_go);
        let returns = matches!(one.standing.stage, Stage::Returning { .. });
        Ok(Next {
            order: one.order,
            place: one.place,
            booking: one.booking.clone(),
            stage: one.standing.stage.clone(),
            moves,
            first: self.is_first(one),
            stop: stop_due(c, one.order, &one.standing)?,
            outputs: match returns {
                true => pinned(c, one.order)?.map_or_else(Vec::new, |(_, row)| row.pin.outputs),
                false => Vec::new(),
            },
            let_go: attached
                .map(|there| there.intent.id)
                // One that just came is of no use yet, and will be at the next look.
                .filter(|card| one.standing.is_done_with(*card) && then.is_done_with(*card))
                .collect(),
        })
    }

    /// What the worker of the card is told to run, or every reason why it is not.
    pub fn launch(
        &self,
        c: &Call,
        one: &One,
        card: Id,
        facts: &Facts,
    ) -> Result<Result<(Run, ScopeLaunch), Vec<Blocker>>, Refusal> {
        let mut why = order_waits(c, one.order)?;
        let (Some(card), Some((order, pinned))) = (self.card(card), pinned(c, one.order)?) else {
            why.push(blocker::because(words::NO_SUCH_WORKLOAD, None));
            return Ok(Err(why));
        };
        let intent = &card.assignment.intent;
        let paid =
            |(at, lines): &(Account, Vec<Id>)| at == card.account() && lines.contains(&intent.line);
        let fit = Fit {
            pin: &pinned.pin,
            request: &order.request,
            facts,
            permitted: pool::permitted(c).iter().any(paid),
            data_may_go: self.data_may_go(card.account(), &one.place),
            has_time: self.still_does(one, card.id()),
        };
        let devices = match fits(&fit) {
            Ok(devices) if why.is_empty() => devices,
            Ok(_) => return Ok(Err(why)),
            Err(blocked) => return Ok(Err([why, blocked].concat())),
        };
        let terms = Terms::of(c, one.order);
        let cutoff_at = window::cutoff_at(terms.as_ref(), &order, self.now);
        let run = Run {
            card: card.id(),
            rate: card.rate(),
            at: self.now,
            until: cutoff_at.unwrap_or(after(self.now, one.booking.work_ms)),
        };
        let required = [
            crate::scope_bounds::MINIMUM_CONTRACT.to_vec(),
            crate::scope_bounds::required_of(&pinned.pin),
        ];
        let job = ScopeLaunch {
            key: one.order,
            scope_form: pinned.pin.scope_form,
            spec: pinned.pin.spec,
            args: pinned.pin.args,
            request: order.request,
            devices,
            cutoff_at: Some(run.until),
            require: required.concat(),
            network: NETWORK_NONE,
            outputs: pinned.pin.outputs,
        };
        Ok(Ok((run, job)))
    }

    pub fn seen(
        &self,
        mine: impl Fn(&Place) -> bool,
        history: usize,
    ) -> (Vec<CardSeen>, Vec<BookingSeen>) {
        // A runtime of one booker is shown where their booking is, as the rest of the read does.
        let shown = |card: &&Card| card.held || mine(&card.assignment.intent.choice.place);
        let cards = self.cards.iter().filter(shown).map(|card| CardSeen {
            card: card.id(),
            account: card.account().clone(),
            kind: card.assignment.intent.choice.kind.clone(),
            held: card.held,
            until: card.ends_at(),
            claimed_until: card.claim.as_ref().map(|(_, claim)| claim.until),
            lane: card
                .claim
                .as_ref()
                .map(|(lane, _)| *lane)
                .filter(|lane| mine(lane)),
            taken: self.on(card.id()).next().is_some(),
        });
        let bookings = self.bookings.iter().filter(|one| mine(&one.place));
        let bookings: Vec<&One> = bookings.collect();
        let over = bookings.iter().filter(|one| one.standing.is_over());
        let mut older = over.count().saturating_sub(history);
        let shown = |one: &&One| {
            let hidden = older > 0 && one.standing.is_over();
            older -= usize::from(hidden);
            !hidden
        };
        let bookings = bookings.into_iter().filter(shown).map(|one| BookingSeen {
            order: one.order,
            booking: one.booking.clone(),
            standing: one.standing.clone(),
            withdrawn: self.withdrawals.get(&one.order).cloned(),
        });
        (cards.collect(), bookings.collect())
    }
}

/// The order and the workload pinned for it.
fn pinned(c: &Call, order: Id) -> Result<Option<(OrderRow, WorkloadRow)>, Refusal> {
    let row: Option<OrderRow> = stored(c, &RowKey::by_id(kinds::ORDER, order))?;
    let Some(row) = row else { return Ok(None) };
    let pinned = stored(c, &RowKey::by_id(kinds::WORKLOAD, row.workload))?;
    Ok(pinned.map(|pinned| (row, pinned)))
}
