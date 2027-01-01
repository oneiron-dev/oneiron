//! The branch of an attempt that an owned machine may take. The pack `gpu` alone knows its machines and places on
//! them: this asks it which would take the work, writes that the attempt goes there, and only then places its order,
//! under a key made from the attempt and its round. Done again, it meets the same order.
//!
//! A call of another pack runs at the place of the act that makes it, and the one loop of the vault is at none of the
//! places orders are at. So each attempt that an owned machine may take has a firing of its own, at its own place,
//! which chooses between that machine and everything rented, and then follows what it chose.

use super::book::Book;
use super::offers::{Work, asked};
use super::place::Now;
use super::{Cut, Entry, Settings, answer};
use crate::forms::gpu::{
    Blocker, CancelArgs, Capabilities, Locality, OrderOutcome, OrderRef, OrderSeen, OrderState,
    PickAsk, PickSeen, PlaceArgs, Wait, Wishes, order_id_by_key,
};
use crate::forms::seen::{Blocked, PassSeen, Take};
use crate::forms::stored;
use crate::forms::{
    AttemptPhase, CodeTrust, DenialAt, FundingTier, IsolationTier, Limits, NetworkEgress,
    PermitRow, Preemptible, Route, RouteRow, V1, WorkloadKind, encode, kit::moment,
};
use crate::names::words;
use crate::permit::{self, Move};
use crate::plan::Bid;
use crate::rank::{self, Facts};
use crate::spec::blocked;
use crate::{ORDER_HOME, gpu};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, Answer, InnerCall, armed_about};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// How often an attempt looks for a machine, and at the one it has.
const LOOK_EVERY_MS: u64 = 15_000;
/// How often one that rents is looked at: it may have to choose again.
const RENTED_EVERY_MS: u64 = 60_000;
/// How long a machine that did not take the work is left alone by the attempt.
const LEFT_ALONE_MS: u64 = 300_000;
/// The most machines looked at.
const MACHINES_MAX: u32 = 256;

/// The next moment of a grid: armings of one row that are made apart meet there and fire once.
pub(super) fn next_on(every_ms: u64, now: Moment) -> Moment {
    let every = every_ms.max(1);
    Moment((now.0 / every).saturating_add(1).saturating_mul(every))
}

/// The key the order of one round of an attempt is placed under.
fn key_of(permit: &PermitRow, round: u32) -> Vec<u8> {
    encode(&(&permit.key, round))
}

fn read<T: DeserializeOwned>(said: &[u8]) -> Option<T> {
    // What stands behind a form is for who asks for it.
    postcard::take_from_bytes(said).ok().map(|(form, _)| form)
}

fn told(why: Blocker) -> Blocked {
    Blocked {
        key: why.key,
        clears_at: why.clears_at,
        ..blocked(why.word)
    }
}

/// Whether an owned machine may take the work at all. It fences nothing in, mounts nothing and proves no moment of a
/// start; what runs there is the pinned workload and no image. It rests on nothing that changes: who attends to an
/// attempt is settled when it is submitted.
pub(super) fn may_run_at_home(work: &Work<'_>) -> Result<(), Blocked> {
    let ext = &work.spec.ext;
    let not = [
        (ext.isolation_tier != IsolationTier::Host, words::ISOLATION),
        (work.trust != CodeTrust::Own, words::ISOLATION),
        (
            ext.workload_kind != WorkloadKind::BatchJob,
            words::UNSUPPORTED,
        ),
        (
            ext.preemptible == Preemptible::Required,
            words::INTERRUPTIBLE,
        ),
        (!ext.image.is_empty(), words::IMAGE),
        (!ext.volume_mounts.is_empty(), words::MOUNT),
        (
            ext.cold_start_ms_max.is_some() || ext.ready_by.is_some(),
            words::NO_START_BOUND,
        ),
    ];
    let why = not.into_iter().find_map(|(is, word)| is.then_some(word));
    why.map_or(Ok(()), |word| Err(blocked(word)))
}

/// What the pack `gpu` says of the order of an attempt.
enum Child {
    /// It waits for the Owner, or for nothing yet.
    Held(Answer),
    /// It stands, and is not over.
    Goes,
    /// It is over, and a machine had started it.
    Over,
    /// It never started and never will: nothing of it stands.
    Never(Name),
    CannotTell(Name),
}

impl Entry<'_> {
    fn ask_gpu(&self, verb: &Name, about: Option<RowKey>, args: &impl Serialize) -> InnerCall {
        let input = ActInput {
            args: encode(args),
            // A yes that comes late places nothing for an attempt that went on.
            binds: about.into_iter().collect(),
            ..ActInput::default()
        };
        self.core.call_verb(verb, &input.encode())
    }

    /// The owned machines, each as something the work could take, or with what speaks against it. A rented machine is
    /// none of them, whoever rented it.
    pub(super) fn home_bids(&self, work: Work<'_>, book: &Book) -> Vec<Bid> {
        let none = |machine: Id, blocked: Vec<Blocked>| Bid {
            provider: gpu::PACK,
            account: machine,
            class: String::new(),
            region: String::new(),
            funding: FundingTier::FreeLocal,
            unit: None,
            maximum: 0,
            take: None,
            key: None,
            blocked,
        };
        let nowhere = |why: Blocked| vec![none(work.place.world, vec![why])];
        let ruled = match work.rule {
            Some(rule) if rule.allow_owned => may_run_at_home(&work),
            Some(_) => Err(blocked(words::DRAW_RULE)),
            None => Err(blocked(words::NO_DRAW_RULE)),
        };
        if let Err(why) = ruled {
            return nowhere(why);
        }
        let Some(workload) = work.workload else {
            return nowhere(blocked(words::UNSUPPORTED));
        };
        let denied = work.permit.map_or(&[][..], |permit| &permit.rejected);
        let rests = denied.iter().filter(|one| {
            one.provider == gpu::PACK && one.clears_at.is_some_and(|at| at > self.cx.at)
        });
        let rented = book.boxes().filter_map(|one| one.machine);
        let ask = PickAsk {
            workload: *workload,
            request: Some(work.spec.resources.clone()),
            wishes: Wishes::default(),
            capabilities: Capabilities::All(Vec::new()),
            machine: None,
            devices: work.limits.devices.clone(),
            avoid: rests.map(|one| one.account).chain(rented).collect(),
            locality: Locality::Home,
            offset: 0,
            limit: MACHINES_MAX,
        };
        let seen = match self.ask_gpu(&gpu::MACHINE_PICK, None, &ask) {
            InnerCall::Done(said) => read::<PickSeen>(&said),
            InnerCall::Refused(refusal) => return nowhere(blocked(refusal.word)),
            InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => None,
        };
        let Some(seen) = seen else {
            return nowhere(blocked(words::BUSY));
        };
        let wanted = &work.limits.machines;
        let listed = seen.candidates.into_iter().zip(0u16..);
        let listed = listed.filter(|(one, _)| {
            (wanted.is_empty() || wanted.contains(&one.machine))
                && !ask.avoid.contains(&one.machine)
        });
        listed
            .map(|(one, place)| {
                let machine = one.machine;
                let fits = one.blocked.is_empty();
                let take = Take::Local {
                    machine,
                    devices: work.limits.devices.clone(),
                };
                let facts = Facts {
                    tier: &FundingTier::FreeLocal,
                    burn_by: None,
                    // The order in which that pack would take them.
                    owner_pref: place,
                    start_bound_ms: None,
                    preemptible: false,
                    provider: gpu::PACK,
                    billing_domain: machine,
                    account: machine,
                    workspace: machine,
                    project: machine,
                    chain: machine,
                    bucket: machine,
                    period: machine,
                    unit: None,
                    maximum: 0,
                    left_above_floor: 0,
                    region: String::new(),
                    class: String::new(),
                    machine,
                    devices: work.limits.devices.clone(),
                    offer_digest: machine,
                };
                Bid {
                    take: fits.then_some(take),
                    key: fits.then(|| rank::key(facts, &asked(self, work))).flatten(),
                    ..none(machine, one.blocked.into_iter().map(told).collect())
                }
            })
            .collect()
    }

    /// The way of an attempt whose next round an owned machine takes.
    pub(super) fn route_home(&self, permit: &PermitRow, round: u32, machine: Id) -> RouteRow {
        let key = key_of(permit, round);
        let gpu_order = order_id_by_key(&permit.key.place, self.cx.for_whom.id, &key);
        RouteRow {
            key: permit.key,
            to: Route::LocalGpu { gpu_order, machine },
        }
    }

    /// `compute.order.home`: one attempt that an owned machine may take. While it waits everything is looked at for
    /// it, here and not in the loop; once a machine was chosen its order is placed, followed and, when the attempt is
    /// taken back, cancelled.
    pub(super) fn attend_order(&self) -> Result<Answer, Refusal> {
        let about = armed_about(self.raw)?;
        let Some((_, permit)) = self.find::<PermitRow>(&about, Cut::All) else {
            return Ok(Answer::default());
        };
        if permit::is_over(permit.phase) {
            return Ok(Answer::default());
        }
        let mut seen = PassSeen {
            v: V1,
            looked_at: 1,
            moved: 0,
            missed: Vec::new(),
        };
        let mut book = Book::read(self);
        let now = match permit.phase {
            AttemptPhase::LocalChosen => match self.child(&permit, &about) {
                Child::Held(waits) => return Ok(waits),
                child => self.follow(&permit, child, &mut book),
            },
            AttemptPhase::Waiting | AttemptPhase::AwaitYes if Settings(self.cx).enabled() => {
                self.advance_all(vec![permit.clone()], &mut book, &mut seen);
                Now::Left
            }
            // What was rented for it is the loop's to follow.
            _ => Now::Left,
        };
        match now {
            Now::Moved => seen.moved += 1,
            Now::Missed(word) => seen.missed.push((permit.key.order, word)),
            Now::Left => {}
        }
        let after = book.permit(&permit.key);
        let chosen = after.is_some_and(|one| one.phase == AttemptPhase::LocalChosen)
            && permit.phase != AttemptPhase::LocalChosen;
        let over = after.is_none_or(|one| permit::is_over(one.phase));
        let every = match after.is_some_and(|one| permit::may_stand(one.phase)) {
            true => RENTED_EVERY_MS,
            false => LOOK_EVERY_MS,
        };
        let said = answer(&seen, book.writes());
        Ok(if over {
            said
        } else if chosen {
            // That it goes there is written first; its order follows at once.
            said.arming(ORDER_HOME, about, Moment(self.cx.at.0.saturating_add(1)))
        } else {
            said.arming(ORDER_HOME, about, next_on(every, self.cx.at))
        })
    }

    fn follow(&self, permit: &PermitRow, child: Child, book: &mut Book) -> Now {
        let now = self.cx.at;
        match child {
            Child::Goes if permit.cancel.is_none() && now >= permit.work.spec.ext.deadline => {
                self.moved(permit, Move::Cancel(words::DEADLINE), book)
            }
            Child::Goes | Child::Held(_) => Now::Left,
            Child::CannotTell(word) => Now::Missed(word),
            Child::Over => self.moved(permit, Move::Charged, book),
            Child::Never(word) => {
                let machine = self.route_of(permit).map_or(permit.key.order, |(_, at)| at);
                let denial = DenialAt {
                    round: permit.round,
                    domain: machine,
                    provider: gpu::PACK,
                    account: machine,
                    word,
                    at: now,
                    clears_at: moment::after(now, LEFT_ALONE_MS),
                };
                let moved = self.moved(permit, Move::Deny(denial), book);
                if matches!(moved, Now::Moved) {
                    book.drop_route(self, &permit.key);
                }
                moved
            }
        }
    }

    fn route_of(&self, permit: &PermitRow) -> Option<(Id, Id)> {
        let found = self.find::<RouteRow>(&stored::route(&permit.key), Cut::All);
        match found?.1.to {
            Route::LocalGpu { gpu_order, machine } => Some((gpu_order, machine)),
            Route::RemoteCompute { .. } => None,
        }
    }

    /// Places the order of the attempt, or meets it; or cancels it, when the attempt is taken back.
    fn child(&self, permit: &PermitRow, about: &RowKey) -> Child {
        let Some((order, machine)) = self.route_of(permit) else {
            return Child::CannotTell(words::NOT_FOUND);
        };
        let key = key_of(permit, permit.round);
        let about = || Some(about.clone());
        let (work, ext) = (&permit.work, &permit.work.spec.ext);
        let said = match &permit.cancel {
            Some(why) => {
                let cancel = CancelArgs {
                    order,
                    why: why.clone(),
                    key: Some(key),
                };
                self.ask_gpu(&gpu::ORDER_CANCEL, about(), &cancel)
            }
            None => {
                let place = PlaceArgs {
                    workload: work.workload_pin,
                    request: Some(work.spec.resources.clone()),
                    cutoff_ms: Some(ext.run_ms),
                    limits: Limits {
                        machines: vec![machine],
                        ..work.limits.clone()
                    },
                    wishes: Wishes::default(),
                    class: work.class,
                    // That machine now, or another choice.
                    wait: Wait::No,
                    retry_on: Vec::new(),
                    rent_from: None,
                    after: None,
                    output_to: work.output_to,
                };
                let args = (place, key);
                let said = self.ask_gpu(&gpu::ORDER_PLACE, about(), &args);
                let opens =
                    matches!(&said, InnerCall::Refused(no) if no.word == gpu::NEEDS_PLACE_OPEN);
                // Work that said it opens no network is not placed as work that does.
                if opens && ext.network_egress != NetworkEgress::None {
                    self.ask_gpu(&gpu::ORDER_PLACE_OPEN, about(), &args)
                } else {
                    said
                }
            }
        };
        let refused = match said {
            InnerCall::Held(held) => return Child::Held(Answer::waiting_on(held)),
            InnerCall::Done(said) => match read::<OrderOutcome>(&said) {
                Some(one) if one.order != order => return Child::CannotTell(words::IN_DOUBT),
                Some(one)
                    if matches!(
                        one.state,
                        OrderState::Open { .. } | OrderState::Placed { .. }
                    ) =>
                {
                    return Child::Goes;
                }
                _ => None,
            },
            InnerCall::DoneNotAtHand(_) => None,
            InnerCall::Refused(refusal) => Some(refusal.word),
        };
        // It is over, or was not placed: only its own row says which, and whether a machine had started it.
        let seen = match self.ask_gpu(&gpu::ORDER_READ, None, &OrderRef { order }) {
            InnerCall::Done(said) => read::<OrderSeen>(&said),
            InnerCall::Refused(no) if no.word == gpu::NO_SUCH_ORDER => {
                return match refused {
                    Some(word) => Child::Never(word),
                    None => Child::CannotTell(words::IN_DOUBT),
                };
            }
            _ => None,
        };
        let Some(seen) = seen.filter(|seen| seen.order == order) else {
            return Child::CannotTell(words::IN_DOUBT);
        };
        let started = !seen.attempts.is_empty() || !seen.placements.is_empty();
        match seen.state.state {
            OrderState::Open { .. } | OrderState::Placed { .. } => Child::Goes,
            OrderState::Done => Child::Over,
            OrderState::GivenUp { .. } | OrderState::Cancelled if started => Child::Over,
            OrderState::GivenUp { why } => Child::Never(why),
            OrderState::Cancelled => Child::Never(words::CANCELLED),
        }
    }
}
