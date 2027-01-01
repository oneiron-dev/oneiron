//! The one loop that chooses. Each waiting attempt gets the first of everything that fits it now, in one write with
//! the locks on what the accounts share; a choice whose money was refused, or that nobody took up in time, goes back
//! and another is made. An attempt whose money is held, or whose create may have left, waits until the issuer closed
//! the hold: given back, it is chosen for again; charged, it is over.

use super::book::Book;
use super::home_gpu::may_run_at_home;
use super::offers::{Quotes, Work};
use super::{Entry, Settings, answer};
use crate::forms::kit::{idem, moment};
use crate::forms::rent::ComputeOffer;
use crate::forms::seen::{FundingView, PassSeen, Plan, Take};
use crate::forms::{AttemptPhase, BoxUsageRow, Closed, DenialAt, OrderClass, PermitRow, V1};
use crate::names::words;
use crate::permit::{self, Move};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::gate_facts::{self, EffectMoney, EffectMoneyAnswer, EffectMoneyRequest};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::{Answer, PortCall};

/// How long an account that was denied is left alone by the attempt: one whose line had no room, and one whose offer
/// nobody took up.
const NO_ROOM_MS: u64 = 600_000;
const NOT_TAKEN_UP_MS: u64 = 60_000;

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
        said.map(|said| said.money).ok_or_else(|| {
            super::refuse(
                words::BAD_FORM,
                "the Gate's word on the money does not read",
            )
        })
    }

    pub(super) fn place_pass(&self) -> Result<Answer, Refusal> {
        let mut book = Book::read(self);
        let mut due: Vec<PermitRow> = book
            .permits()
            .map(|(_, permit)| permit)
            .filter(|permit| {
                use AttemptPhase as P;
                permit::may_stand(permit.phase)
                    || matches!(permit.phase, P::Waiting | P::AwaitYes | P::Issuing)
            })
            .cloned()
            .collect();
        // First what waits for the issuer, so that what it frees can be taken in this pass; then by class and age.
        due.sort_by_key(|permit| {
            let class = match permit.work.class {
                OrderClass::Interactive => 0,
                OrderClass::Normal => 1,
                OrderClass::Background => 2,
            };
            let waits = matches!(permit.phase, AttemptPhase::Waiting | AttemptPhase::AwaitYes);
            (waits, class, permit.submitted_at, permit.key)
        });
        let mut seen = PassSeen {
            v: V1,
            looked_at: 0,
            moved: 0,
            missed: Vec::new(),
        };
        self.advance_all(due, &mut book, &mut seen);
        let batch = book.writes();
        if batch.is_empty() && seen.missed.is_empty() {
            return Ok(Answer::default());
        }
        Ok(answer(&seen, batch))
    }

    /// Moves each of these attempts as far as it goes now.
    pub(super) fn advance_all(&self, due: Vec<PermitRow>, book: &mut Book, seen: &mut PassSeen) {
        let quotes = Quotes::default();
        for mut permit in due {
            seen.looked_at += 1;
            let mut moved = false;
            // What was denied is chosen again at once.
            loop {
                match self.advance(&permit, book, &quotes) {
                    Now::Left => break,
                    Now::Missed(word) => {
                        seen.missed.push((permit.key.order, word));
                        break;
                    }
                    Now::Moved => moved = true,
                }
                let after = book.permits().find(|(_, one)| one.key == permit.key);
                let Some((_, after)) = after.filter(|(_, one)| one.phase == AttemptPhase::Waiting)
                else {
                    break;
                };
                permit = after.clone();
            }
            seen.moved += u32::from(moved);
        }
    }

    fn advance(&self, permit: &PermitRow, book: &mut Book, quotes: &Quotes) -> Now {
        let now = self.cx.at;
        if permit::may_stand(permit.phase) {
            return self.closed(permit, book);
        }
        let ext = &permit.work.spec.ext;
        let too_late = now
            .0
            .checked_add(ext.run_ms)
            .is_none_or(|ends| ends > ext.deadline.0);
        if too_late {
            return self.moved(permit, Move::Cancel(words::DEADLINE), book);
        }
        if permit.phase == AttemptPhase::Issuing {
            return self.issued(permit, book);
        }
        let rule = self.rule_of(permit);
        let work = Work {
            rule: rule.as_ref(),
            ..Work::of(permit)
        };
        // What an owned machine may take is attended to at its own place.
        if self.cx.place != permit.key.place && may_run_at_home(&work).is_ok() {
            return Now::Left;
        }
        let plan = self.plan_for(work, book, FundingView::NonCash, Some(quotes));
        match self.choice(permit, plan, book) {
            Some(Chosen::Rented(what)) => self.moved(permit, what, book),
            Some(Chosen::Owned { machine, round }) => {
                let moved = self.moved(permit, Move::TakeOwned, book);
                if matches!(moved, Now::Moved) {
                    book.put_route(self.route_home(permit, round, machine));
                }
                moved
            }
            None => Now::Left,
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
                book.put_domain(locked);
            }
        } else {
            book.unlock(&next.key);
        }
        book.put_permit(next);
        Now::Moved
    }

    /// What to do with an attempt nobody was asked for: the pick, or the one offer that waits for the Owner's yes.
    fn choice(&self, permit: &PermitRow, plan: Plan, book: &Book) -> Option<Chosen> {
        let round = permit::next_round(permit)?;
        let effect =
            |offer: &ComputeOffer| idem::effect_id(&permit.key, round, &idem::offer_digest(offer));
        let take = plan.pick.map(|pick| pick.take);
        if let Some(Take::Local { machine, .. }) = take {
            return Some(Chosen::Owned { machine, round });
        }
        if let Some(Take::Remote { offer }) = take {
            let account = book.account(&offer.provider, &offer.account)?;
            return Some(Chosen::Rented(Move::Choose {
                effect: effect(&offer),
                domains: permit::domains_of(account),
                offer,
            }));
        }
        let waits = permit.phase == AttemptPhase::AwaitYes;
        let stands = permit
            .plan
            .as_ref()
            .is_some_and(|offer| in_time(offer, self.cx.at));
        if waits && stands && Settings(self.cx).cash_enabled() {
            return None;
        }
        let cash = plan.cash.into_iter().find(|one| one.blocked.is_empty());
        let what = match cash {
            Some(one) => Some(Move::AskCash {
                effect: effect(&one.offer),
                offer: Box::new(one.offer),
            }),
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
                let denial = denial(&gone, offer, book, word, at, NOT_TAKEN_UP_MS);
                let moved = self.moved(&gone, Move::Deny(denial), book);
                if matches!(moved, Now::Moved) {
                    book.drop_route(self, &permit.key);
                    book.put_box(BoxUsageRow {
                        closed: Some(Closed::Returned { at }),
                        ..made
                    });
                }
                moved
            }
            EffectMoney::Settled(seen) if permit.phase == AttemptPhase::AwaitInvoice => {
                let moved = self.moved(permit, Move::Charged, book);
                if matches!(moved, Now::Moved) {
                    let amount = seen.amount;
                    book.put_box(BoxUsageRow {
                        closed: Some(Closed::Charged { at, amount }),
                        ..made
                    });
                }
                moved
            }
            EffectMoney::None | EffectMoney::NoRoom => Now::Missed(words::IN_DOUBT),
            EffectMoney::Reserved(_) | EffectMoney::Settled(_) => Now::Left,
        }
    }

    /// An attempt that was chosen and waits for its money.
    fn issued(&self, permit: &PermitRow, book: &mut Book) -> Now {
        let (Some(offer), Some(effect)) = (&permit.plan, permit.effect) else {
            return Now::Missed(words::BAD_FORM);
        };
        let money = match self.money_of(effect, &permit.key.place) {
            Ok(money) => money,
            Err(refusal) => return Now::Missed(refusal.word),
        };
        let shut = permit.domains.iter().find_map(|id| {
            let row = book.domain(id)?;
            permit::is_open(row).err()
        });
        let (word, rest) = match money {
            EffectMoney::NoRoom => (words::CAP_REACHED, NO_ROOM_MS),
            EffectMoney::Returned => (words::OFFER_CHANGED, NOT_TAKEN_UP_MS),
            EffectMoney::None if !in_time(offer, self.cx.at) => {
                (words::OFFER_EXPIRED, NOT_TAKEN_UP_MS)
            }
            EffectMoney::None => match shut {
                Some(why) => (why.word, NOT_TAKEN_UP_MS),
                None => return Now::Left,
            },
            // Its money is held, or was paid: nobody else is asked until that is undone.
            EffectMoney::Reserved(_) | EffectMoney::Settled(_) => return Now::Left,
        };
        let denial = denial(permit, offer, book, word, self.cx.at, rest);
        self.moved(permit, Move::Deny(denial), book)
    }
}

/// The offer can still be taken up.
pub(super) fn in_time(offer: &ComputeOffer, now: Moment) -> bool {
    now < offer.expires && now < offer.latest_accept
}

/// The denial of one account, told of the balance it draws on.
pub(super) fn denial(
    permit: &PermitRow,
    offer: &ComputeOffer,
    book: &Book,
    word: Name,
    now: Moment,
    rest_ms: u64,
) -> DenialAt {
    let account = book.account(&offer.provider, &offer.account);
    DenialAt {
        round: permit.round,
        domain: account.map_or(offer.account, |account| account.billing_domain),
        provider: offer.provider.clone(),
        account: offer.account,
        word,
        at: now,
        clears_at: moment::after(now, rest_ms),
    }
}
