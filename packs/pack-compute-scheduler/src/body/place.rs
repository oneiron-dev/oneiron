//! The one loop that chooses. Each waiting attempt gets the first of everything that fits it now, in one write with
//! the locks on what the accounts share; a choice whose money was refused, or that nobody took up in time, goes back
//! and another is made. An attempt whose money is held, or whose create may have left, waits until the issuer closed
//! the hold: given back, it is chosen for again; charged, it is over.

use super::book::Book;
use super::home_gpu::may_run_at_home;
use super::offers::{QUOTES_MAX, Quotes, Scan, Work};
use super::{Cut, Entry, Settings, answer};
use crate::ORDER_HOME;
use crate::forms::kit::{idem, moment};
use crate::forms::rent::ComputeOffer;
use crate::forms::seen::{FundingView, PassSeen, Plan, Take};
use crate::forms::stored::Kept;
use crate::forms::{
    AttemptKey, AttemptPhase, BoxUsageRow, Closed, DenialAt, Invoice, OfAccount, OrderClass,
    PermitRow, VolumeUsageRow,
};
use crate::leak;
use crate::names::words;
use crate::permit::{self, Choice, Move};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::gate_facts::{self, EffectMoney, EffectMoneyAnswer, EffectMoneyRequest};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::Batch;
use core_pack_api::{Answer, PortCall};
use std::collections::VecDeque;

/// How long an account that was denied is left alone by the attempt: one whose line had no room, and one whose offer
/// nobody took up.
const NO_ROOM_MS: u64 = 600_000;
const NOT_TAKEN_UP_MS: u64 = 60_000;
/// After how long without a write an attempt that an owned machine may take is attended to anew.
const LOST_MS: u64 = 600_000;

/// What became of one attempt in a pass.
pub(super) enum Now {
    Left,
    Moved,
    /// It could not be looked at.
    Missed(Name),
}

/// What an attempt goes on with.
enum Chosen {
    Rented(Move),
    Owned { machine: Id, round: u32 },
}

/// What the quotes of one pass came to for the attempts that still wait after it.
#[derive(Default)]
struct Turns {
    /// One could be asked for, and no quote was left for it.
    any_starved: bool,
    /// Those that were asked for everywhere.
    completed: Vec<AttemptKey>,
}

impl Turns {
    fn saw(&mut self, permit: &PermitRow, scan: Scan) {
        self.any_starved |= scan.hit_busy && scan.asked_to == permit.quotes_from;
        if scan.completed_scan {
            self.completed.push(permit.key);
        }
    }
}

/// Nobody is asked to run it yet.
fn waits(permit: &PermitRow) -> bool {
    matches!(permit.phase, AttemptPhase::Waiting | AttemptPhase::AwaitYes)
}

impl Entry<'_> {
    /// How the money of an effect stands at the place its row is at. Only the Gate knows it.
    pub(super) fn money_of(&self, effect: Id, place: &Place) -> Result<EffectMoney, Refusal> {
        let call = PortCall::new(gate_facts::PORT, gate_facts::EFFECT_MONEY);
        let ask = EffectMoneyRequest {
            effect,
            place: self.own().then_some(*place),
        };
        let bytes = self.core.call_port(&call, &ask.encode(), None).answered()?;
        let said = EffectMoneyAnswer::read(&bytes);
        let why = "the Gate's word on the money does not read";
        let said = said.ok_or_else(|| super::refuse(words::BAD_FORM, why))?;
        Ok(said.money)
    }

    pub(super) fn place_pass(&self) -> Result<Answer, Refusal> {
        let mut book = Book::read(self);
        use AttemptPhase as P;
        let goes = |permit: &&PermitRow| {
            permit::may_stand(permit.phase)
                || permit::is_unsettled(permit)
                || waits(permit)
                || permit.phase == P::Issuing
        };
        let mut due: Vec<_> = book.permits.iter().filter(goes).cloned().collect();
        // First what waits for the issuer, so that what it frees can be taken in this pass; then by turn, and in one
        // turn by class and age.
        due.sort_by_key(|permit| {
            let class = match permit.work.class {
                OrderClass::Interactive => 0,
                OrderClass::Normal => 1,
                OrderClass::Background => 2,
            };
            let turn = (waits(permit), permit.quote_pass);
            (turn, class, permit.submitted_at, permit.key)
        });
        let mut seen = super::pass(0);
        self.advance_all(due, &mut book, &mut seen);
        // One that is attended to at its own place and was not written for long may have lost its firing: it is had
        // again. A firing that was not lost is only brought forward.
        let lost = book.permits.rows().filter(|(row, one)| {
            let late = row.stamp.when.0.saturating_add(LOST_MS) <= self.cx.at.0;
            let waits = matches!(one.phase, P::Waiting | P::LocalChosen);
            late && waits && may_run_at_home(&Work::of(one, None)).is_ok()
        });
        let lost: Vec<PermitRow> = lost.map(|(_, one)| one.clone()).collect();
        for one in &lost {
            book.permits.put(one.clone());
        }
        let batch = book.writes();
        if batch.is_empty() && seen.missed.is_empty() {
            return Ok(Answer::default());
        }
        Ok(lost.iter().fold(answer(&seen, batch), |said, one| {
            said.arming(ORDER_HOME, one.row_key(), self.cx.at)
        }))
    }

    /// Moves each of these attempts as far as it goes now. Where the quotes of the act left out one that waits, those
    /// that had theirs go behind it in the next pass.
    pub(super) fn advance_all(&self, due: Vec<PermitRow>, book: &mut Book, seen: &mut PassSeen) {
        let (quotes, mut turns) = (Quotes::default(), Turns::default());
        let waiting = due.iter().filter(|permit| waits(permit));
        let max_pass = waiting.map(|permit| permit.quote_pass).max().unwrap_or(0);
        let mut due = VecDeque::from(due);
        while let Some(mut permit) = due.pop_front() {
            if self.lets_others_first(&permit, &due, book, &quotes) {
                due.push_back(permit);
                continue;
            }
            seen.looked_at += 1;
            let mut moved = false;
            // What was denied is chosen again at once.
            loop {
                match self.advance(&permit, book, &quotes, &mut turns) {
                    Now::Left => break,
                    Now::Missed(word) => {
                        seen.missed.push((permit.key.order, word));
                        break;
                    }
                    Now::Moved => moved = true,
                }
                match book.permit(&permit.key) {
                    Some(after) if after.phase == AttemptPhase::Waiting => permit = after.clone(),
                    _ => break,
                }
            }
            seen.moved += u32::from(moved);
        }
        if !turns.any_starved {
            return;
        }
        let quote_pass = max_pass.saturating_add(1);
        for key in turns.completed {
            let one = book.permit(&key).cloned();
            if let Some(one) = one.filter(|one| one.phase == AttemptPhase::Waiting) {
                book.permits.put(PermitRow {
                    quotes_from: 0,
                    quote_pass,
                    ..one
                });
            }
        }
    }

    /// The offer of this attempt waits for the Owner's yes and can still be had.
    fn awaits_a_yes(&self, permit: &PermitRow) -> bool {
        let mut plans = permit.plan.iter();
        permit.phase == AttemptPhase::AwaitYes
            && plans.any(|offer| in_time(offer, self.cx.at))
            && Settings(self.cx).cash_enabled()
    }

    /// Whether the attempt is looked at after the rest. One whose offer awaits a yes never changes its turn, since the
    /// yes names the version of its row; so half of the quotes are kept for those that have no offer.
    fn lets_others_first(
        &self,
        permit: &PermitRow,
        rest: &VecDeque<PermitRow>,
        book: &Book,
        quotes: &Quotes,
    ) -> bool {
        if !self.awaits_a_yes(permit) || rest.iter().all(|one| self.awaits_a_yes(one)) {
            return false;
        }
        let may_ask = book.chains(&permit.key.place, self.cx.at).len();
        quotes.asked() + may_ask > QUOTES_MAX / 2
    }

    fn advance(
        &self,
        permit: &PermitRow,
        book: &mut Book,
        quotes: &Quotes,
        turns: &mut Turns,
    ) -> Now {
        let now = self.cx.at;
        if permit::may_stand(permit.phase) {
            return self.closed(permit, book);
        }
        if permit::is_unsettled(permit) {
            return self.taken_back(permit, book);
        }
        let ext = &permit.work.spec.ext;
        let ends = now.0.checked_add(ext.run_ms);
        if ends.is_none_or(|ends| ends > ext.deadline.0) {
            return self.moved(permit, Move::Cancel(words::DEADLINE), book);
        }
        if permit.phase == AttemptPhase::Issuing {
            return self.issued(permit, book);
        }
        let rule = self.rule_of(permit);
        let work = Work::of(permit, rule.as_ref());
        // What an owned machine may take is attended to at its own place.
        if self.cx.place != permit.key.place && may_run_at_home(&work).is_ok() {
            return Now::Left;
        }
        let (view, from) = (FundingView::NonCash, permit.quotes_from);
        let (plan, scan) = self.plan_from(work, book, view, Some(quotes), from);
        match self.choice(permit, plan, book) {
            Some(Chosen::Rented(what)) => self.moved(permit, what, book),
            Some(Chosen::Owned { machine, round }) => {
                let moved = self.moved(permit, Move::TakeOwned, book);
                if matches!(moved, Now::Moved) {
                    let route = self.route_home(permit, round, machine);
                    book.put_beside(route.over(permit.key.place, None));
                }
                moved
            }
            // A yes to its offer names the row as it stands.
            None if self.awaits_a_yes(permit) => Now::Left,
            None => {
                turns.saw(permit, scan);
                // One pass could not ask everybody, and nobody it asked will do: the next one goes on from there, and
                // the one after the last chain from the first.
                if scan.asked_to != from {
                    book.permits.put(PermitRow {
                        quotes_from: scan.asked_to,
                        ..permit.clone()
                    });
                }
                Now::Left
            }
        }
    }

    /// Writes the move into the book, and frees what the attempt no longer draws on.
    pub(super) fn moved(&self, permit: &PermitRow, what: Move, book: &mut Book) -> Now {
        let Ok(next) = permit::step(permit, what, self.cx.at) else {
            return Now::Missed(words::BUSY);
        };
        if next == *permit {
            return Now::Left;
        }
        if next.phase == AttemptPhase::Issuing {
            for id in &next.domains {
                let locked = book.domain(id).map(|row| permit::lock(row, &next.key));
                let Some(Ok(locked)) = locked else {
                    return Now::Missed(words::BUSY);
                };
                book.domains.put(locked);
            }
            book.put_beside(self.mounting(&next));
        } else {
            book.unlock(&next.key);
        }
        book.permits.put(next);
        Now::Moved
    }

    /// The volumes an attempt goes on to mount, each written as used now: a delete that read them free is over an older
    /// row, and fails.
    pub(super) fn mounting(&self, permit: &PermitRow) -> Batch {
        let (Some(offer), mounts) = (&permit.plan, &permit.work.spec.ext.volume_mounts) else {
            return Batch::new();
        };
        let mut batch = Batch::new();
        if mounts.is_empty() {
            return batch;
        }
        for (row, one) in self.all::<VolumeUsageRow>(&[], Cut::All) {
            let named = mounts.iter().any(|mount| leak::is_of(mount, &one));
            if named && one.at() == offer.at() {
                let mut used = one;
                used.last_used_at = Some(self.cx.at);
                batch = batch.and(used.again(&row));
            }
        }
        batch
    }

    /// What to do with an attempt nobody was asked for: the pick, or the one offer that waits for the Owner's yes.
    fn choice(&self, permit: &PermitRow, plan: Plan, book: &Book) -> Option<Chosen> {
        let round = permit::next_round(permit)?;
        let choice = |offer: Box<ComputeOffer>, domains| {
            let effect = idem::effect_id(&permit.key, round, &idem::offer_digest(&offer));
            let approved = book.approved(&offer)?;
            Some(Choice {
                offer,
                effect,
                domains,
                approved,
            })
        };
        let take = plan.pick.map(|pick| pick.take);
        if let Some(Take::Local { machine, .. }) = take {
            return Some(Chosen::Owned { machine, round });
        }
        if let Some(Take::Remote { offer }) = take {
            let domains = permit::domains_of(book.account(offer.at())?);
            return Some(Chosen::Rented(Move::Choose(choice(offer, domains)?)));
        }
        if self.awaits_a_yes(permit) {
            return None;
        }
        let waits = permit.phase == AttemptPhase::AwaitYes;
        let cash = plan.cash.into_iter().find(|one| one.blocked.is_empty());
        let what = match cash {
            Some(one) => Some(Move::AskCash(choice(Box::new(one.offer), Vec::new())?)),
            None => waits.then_some(Move::Withdraw),
        };
        what.map(Chosen::Rented)
    }

    /// An attempt that was asked for, and whose hold the issuer may have closed since. Only a hold that was given back
    /// lets another be asked, and only where nothing was ever shown to stand: a word of the provider alone does not.
    fn closed(&self, permit: &PermitRow, book: &mut Book) -> Now {
        let (Some(offer), Some(effect)) = (&permit.plan, permit.effect) else {
            return Now::Missed(words::BAD_FORM);
        };
        let Some(made) = book.made_by(&effect).cloned() else {
            return Now::Missed(words::NOT_FOUND);
        };
        let money = match self.money_of(effect, &permit.key.place) {
            Ok(money) => money,
            Err(refusal) => return Now::Missed(refusal.word),
        };
        let at = self.cx.at;
        match money {
            EffectMoney::Returned if made.resource.is_some() => Now::Missed(words::IN_DOUBT),
            EffectMoney::Returned => {
                let Ok(gone) = permit::step(permit, Move::Gone, at) else {
                    return Now::Missed(words::BUSY);
                };
                let word = words::NEVER_CREATED;
                let balance = &made.billing_domain;
                let denial = denial(&gone, offer.at(), balance, word, at, NOT_TAKEN_UP_MS);
                let moved = self.moved(&gone, Move::Deny(denial), book);
                if matches!(moved, Now::Moved) {
                    book.drop_route(self, &permit.key);
                    book.boxes.put(BoxUsageRow {
                        closed: Some(Closed::Returned { at }),
                        ..made
                    });
                }
                moved
            }
            EffectMoney::Settled(seen) if permit.phase == AttemptPhase::AwaitInvoice => {
                let last = made.invoice.filter(|one| one.last);
                let amount = last.map_or(seen.amount, |one| one.amount);
                self.charged(permit, made, amount, book)
            }
            // The Gate does not close a hold that less was held in than is asked for, whatever the issuer writes of the
            // rest. The attempt is over here all the same; what is asked for stays in the create's row for the issuer,
            // and the balance stays shut.
            EffectMoney::Reserved(_) if permit.phase == AttemptPhase::AwaitInvoice => {
                let over = |one: &Invoice| one.last && one.amount > made.maximum;
                match made.invoice.filter(over) {
                    Some(last) => self.charged(permit, made, last.amount, book),
                    None => Now::Left,
                }
            }
            EffectMoney::None | EffectMoney::NoRoom => Now::Missed(words::IN_DOUBT),
            EffectMoney::Reserved(_) | EffectMoney::Settled(_) => Now::Left,
        }
    }

    /// The attempt is over, and this is what it came to. More than was held is a dispute, which shuts the balance.
    fn charged(&self, permit: &PermitRow, made: BoxUsageRow, amount: u64, book: &mut Book) -> Now {
        let moved = self.moved(permit, Move::Charged, book);
        if matches!(moved, Now::Moved) {
            let at = self.cx.at;
            let over = amount > made.maximum;
            let domain = book.domain(&made.billing_domain).cloned();
            let shut = domain.filter(|_| over);
            if let Some(shut) = shut.and_then(|one| permit::quarantine(&one)) {
                book.domains.put(shut);
            }
            book.boxes.put(BoxUsageRow {
                closed: Some(match over {
                    true => Closed::Disputed { at, amount },
                    false => Closed::Charged { at, amount },
                }),
                ..made
            });
        }
        moved
    }

    /// An attempt that was chosen and waits for its money. That the Gate knows of none says nothing: the issuer may be
    /// reserving it, or it stands where this cannot see. Only a refusal, or a hold that was given back, lets another
    /// be asked.
    fn issued(&self, permit: &PermitRow, book: &mut Book) -> Now {
        let (Some(offer), Some(effect)) = (&permit.plan, permit.effect) else {
            return Now::Missed(words::BAD_FORM);
        };
        let (word, rest) = match self.money_of(effect, &permit.key.place) {
            Err(refusal) => return Now::Missed(refusal.word),
            Ok(EffectMoney::NoRoom) => (words::CAP_REACHED, NO_ROOM_MS),
            Ok(EffectMoney::Returned) => (words::OFFER_CHANGED, NOT_TAKEN_UP_MS),
            Ok(EffectMoney::None) if !in_time(offer, self.cx.at) => {
                return Now::Missed(words::IN_DOUBT);
            }
            // Its money may come, is held, or was paid: nobody else is asked until that is undone.
            Ok(_) => return Now::Left,
        };
        let account = book.account(offer.at());
        let balance = account.map_or(offer.account, |account| account.billing_domain);
        let denial = denial(permit, offer.at(), &balance, word, self.cx.at, rest);
        self.moved(permit, Move::Deny(denial), book)
    }

    /// An attempt that was taken back while it waited for its money: what was held for it, if anything, goes back. Its
    /// row is what the issuer finds that by, and it is counted until then.
    fn taken_back(&self, permit: &PermitRow, book: &mut Book) -> Now {
        let (Some(offer), Some(effect)) = (&permit.plan, permit.effect) else {
            return Now::Missed(words::BAD_FORM);
        };
        let late = Moment(offer.latest_accept.0.saturating_add(NO_ROOM_MS)) <= self.cx.at;
        match self.money_of(effect, &permit.key.place) {
            Err(refusal) => Now::Missed(refusal.word),
            Ok(EffectMoney::Reserved(_) | EffectMoney::Settled(_)) => Now::Missed(words::IN_DOUBT),
            Ok(EffectMoney::None) if !late => Now::Left,
            // It was refused or given back, or nobody took it up before the offer was long over, which no issuer
            // reserves for.
            Ok(_) => {
                let domains = Vec::new();
                book.permits.put(PermitRow {
                    domains,
                    ..permit.clone()
                });
                Now::Moved
            }
        }
    }
}

/// The offer can still be taken up.
pub(super) fn in_time(offer: &ComputeOffer, now: Moment) -> bool {
    now < offer.expires && now < offer.latest_accept
}

/// The denial of one account, or of one machine, told of the balance it draws on.
pub(super) fn denial(
    permit: &PermitRow,
    (provider, account): (&Name, &Id),
    balance: &Id,
    word: Name,
    now: Moment,
    rest_ms: u64,
) -> DenialAt {
    DenialAt {
        round: permit.round,
        domain: *balance,
        provider: provider.clone(),
        account: *account,
        word,
        at: now,
        clears_at: moment::after(now, rest_ms),
    }
}
