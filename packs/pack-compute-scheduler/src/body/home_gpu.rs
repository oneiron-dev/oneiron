//! The branch of an attempt that an owned machine may take. The pack `gpu` alone knows its machines and places on
//! them: this asks it which would take the work, writes that the attempt goes there, and only then places its order,
//! under a key made from the attempt and its round. Done again, it meets the same order.
//!
//! A call of another pack runs at the place of the act that makes it, and the one loop of the vault is at none of the
//! places orders are at. So each attempt that an owned machine may take has a firing of its own, at its own place,
//! which chooses between that machine and everything rented, and then follows what it chose.

use super::book::Book;
use super::offers::{Work, asked};
use super::place::{Now, denial};
use super::{Cut, Entry, Settings, answer};
use crate::forms::gpu::{
    Blocker, CancelArgs, Capabilities, Locality, OrderOutcome, OrderRef, OrderSeen, OrderState,
    PickAsk, PickSeen, PlaceArgs, Request, Wait, Wishes, WorkloadPin, WorkloadRef, WorkloadSeen,
    order_id_by_key,
};
use crate::forms::seen::{Blocked, Take};
use crate::forms::stored;
use crate::forms::{
    Arch, AttemptPhase, CodeTrust, ComputeSpec, FundingTier, IsolationTier, Limits, NetworkEgress,
    Os, PermitRow, Preemptible, Route, RouteRow, WorkloadKind, encode,
};
use crate::names::words;
use crate::permit::{self, Move};
use crate::plan::Bid;
use crate::rank::{self, Facts};
use crate::spec::blocked;
use crate::{ORDER_HOME, gpu, spec};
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
/// start, no platform and no list of what may be reached; what runs there is the pinned workload and no image. It rests on nothing that changes: who attends to an
/// attempt is settled when it is submitted.
pub(super) fn may_run_at_home(work: &Work<'_>) -> Result<(), Blocked> {
    let ext = &work.spec.ext;
    let (kind, stops, network) = (ext.workload_kind, ext.preemptible, &ext.network_egress);
    let opens = [NetworkEgress::None, NetworkEgress::Direct].contains(network);
    let timed = ext.cold_start_ms_max.is_some() || ext.ready_by.is_some();
    let not = [
        (ext.isolation_tier != IsolationTier::Host, words::ISOLATION),
        (work.trust != CodeTrust::Own, words::ISOLATION),
        (kind != WorkloadKind::BatchJob, words::UNSUPPORTED),
        (stops == Preemptible::Required, words::INTERRUPTIBLE),
        (!ext.image.is_empty(), words::IMAGE),
        ((ext.arch, ext.os) != (Arch::Any, Os::Any), words::ARCH),
        (!opens, words::EGRESS),
        (spec::disk(work.spec).is_none(), words::TOO_LARGE),
        (!ext.volume_mounts.is_empty(), words::MOUNT),
        (timed, words::NO_START_BOUND),
    ];
    let why = not.into_iter().find_map(|(is, word)| is.then_some(word));
    why.map_or(Ok(()), |word| Err(blocked(word)))
}

/// What the pack `gpu` is asked for: what the work keeps and what ends with it are one disk there.
fn request_of(spec: &ComputeSpec) -> Option<Request> {
    Some(Request {
        disk_mib: spec::disk(spec)?,
        ..spec.resources.clone()
    })
}

/// What the pack `gpu` says of the order of an attempt.
enum Child {
    /// It waits for the Owner, or for nothing yet.
    Held(Box<Answer>),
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

    /// What the vault's own store holds under the id of a workload, while it was not withdrawn.
    fn workload(&self, workload: &Id) -> Option<WorkloadPin> {
        let ask = WorkloadRef {
            workload: *workload,
        };
        let InnerCall::Done(said) = self.ask_gpu(&gpu::WORKLOAD_READ, None, &ask) else {
            return None;
        };
        let seen = read::<WorkloadSeen>(&said)?;
        (seen.workload == *workload && !seen.row.withdrawn).then_some(seen.row.pin)
    }

    /// Whose code the workload is, for the one who calls.
    pub(super) fn trust_in(&self, workload: Option<&Id>) -> CodeTrust {
        let in_person = self.by_the_owner().is_ok();
        let pinned = in_person && workload.is_some_and(|one| self.workload(one).is_some());
        spec::trust_of(pinned, in_person)
    }

    /// Whether the order of an attempt may be placed for the first time now: everything that may have changed since
    /// its machine was chosen is asked again.
    fn may_start(&self, permit: &PermitRow) -> Result<Request, Name> {
        let ext = &permit.work.spec.ext;
        if !Settings(self.cx).enabled() {
            return Err(words::OFF);
        }
        if !self.rule_of(permit).is_some_and(|rule| rule.allow_owned) {
            return Err(words::DRAW_RULE);
        }
        may_run_at_home(&Work::of(permit, None)).map_err(|why| why.word)?;
        spec::start(ext, None, self.cx.at, ext.deadline).map_err(|why| why.word)?;
        let pin = self.workload(&permit.work.workload_pin);
        let pin = pin.ok_or(words::UNSUPPORTED)?;
        // The workload opens a network exactly where the order says so.
        let opens = pin.network.as_str() != "none";
        if opens != (ext.network_egress != NetworkEgress::None) {
            return Err(words::EGRESS);
        }
        request_of(&permit.work.spec).ok_or(words::TOO_LARGE)
    }

    /// The owned machines, each as something the work could take, or with what speaks against it. A rented machine is
    /// none of them, whoever rented it.
    pub(super) fn home_bids(&self, work: Work<'_>, book: &Book) -> Vec<Bid> {
        let nowhere = |why: Blocked| vec![Bid::none((&gpu::PACK, &work.place.world), vec![why])];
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
        let rented = book.boxes.iter().filter_map(|one| one.machine);
        let ask = PickAsk {
            workload: *workload,
            request: request_of(work.spec),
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
        let may = |it: &Id| (wanted.is_empty() || wanted.contains(it)) && !ask.avoid.contains(it);
        let listed = seen.candidates.into_iter().zip(0u16..);
        listed
            .filter(|(one, _)| may(&one.machine))
            .map(|(one, place)| {
                let machine = one.machine;
                let fits = one.blocked.is_empty();
                let take = Take::Local {
                    machine,
                    devices: work.limits.devices.clone(),
                };
                // `owner_pref`: the order in which that pack would take them.
                let facts = made!(Facts: work.limits => devices;
                    tier: &FundingTier::FreeLocal, burn_by: None, owner_pref: place,
                    start_bound_ms: None, preemptible: false, provider: gpu::PACK,
                    billing_domain: machine, account: machine, workspace: machine, project: machine, chain: machine,
                    bucket: machine, period: machine, unit: None, maximum: 0, left_above_floor: 0,
                    region: String::new(), class: String::new(), machine, offer_digest: machine);
                Bid {
                    take: fits.then_some(take),
                    key: fits.then(|| rank::key(facts, &asked(self, work))).flatten(),
                    ..Bid::none((&gpu::PACK, &machine), one.blocked.into_iter().map(told).collect())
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
        let mut seen = super::pass(1);
        let mut book = Book::read(self);
        let now = match permit.phase {
            AttemptPhase::LocalChosen => match self.child(&permit, &about) {
                Child::Held(waits) => return Ok(*waits),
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
        // From now on its order stands, whatever is read of it later.
        let stands = PermitRow {
            placed: true,
            ..permit.clone()
        };
        match child {
            Child::Goes if permit.cancel.is_none() && now >= permit.work.spec.ext.deadline => {
                self.moved(&stands, Move::Cancel(words::DEADLINE), book)
            }
            Child::Goes => {
                if !permit.placed {
                    book.permits.put(stands);
                }
                Now::Left
            }
            Child::Held(_) => Now::Left,
            Child::CannotTell(word) => Now::Missed(word),
            Child::Over => self.moved(permit, Move::Charged, book),
            Child::Never(word) => {
                let machine = self.route_of(permit).map_or(permit.key.order, |(_, at)| at);
                let at = (&gpu::PACK, &machine);
                let denial = denial(permit, at, &machine, word, now, LEFT_ALONE_MS);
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

    /// Places the order of the attempt, once; follows it from then on; or cancels it, when the attempt is taken back.
    fn child(&self, permit: &PermitRow, about: &RowKey) -> Child {
        let Some((order, machine)) = self.route_of(permit) else {
            return Child::CannotTell(words::NOT_FOUND);
        };
        let key = key_of(permit, permit.round);
        let about = || Some(about.clone());
        let (work, ext) = (&permit.work, &permit.work.spec.ext);
        let said = match &permit.cancel {
            None if permit.placed => None,
            Some(why) => {
                let cancel = CancelArgs {
                    order,
                    why: why.clone(),
                    key: Some(key),
                };
                Some(self.ask_gpu(&gpu::ORDER_CANCEL, about(), &cancel))
            }
            None => {
                let request = match self.may_start(permit) {
                    Ok(request) => Some(request),
                    Err(word) => return Child::Never(word),
                };
                let place = PlaceArgs {
                    workload: work.workload_pin,
                    request,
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
                Some(if opens && ext.network_egress != NetworkEgress::None {
                    self.ask_gpu(&gpu::ORDER_PLACE_OPEN, about(), &args)
                } else {
                    said
                })
            }
        };
        let refused = match said {
            Some(InnerCall::Held(held)) => return Child::Held(Box::new(Answer::waiting_on(held))),
            Some(InnerCall::Done(said)) => match read::<OrderOutcome>(&said) {
                Some(one) if one.order != order => return Child::CannotTell(words::IN_DOUBT),
                Some(one) => match one.state {
                    OrderState::Open { .. } | OrderState::Placed { .. } => return Child::Goes,
                    _ => None,
                },
                None => None,
            },
            Some(InnerCall::Refused(refusal)) => Some(refusal.word),
            Some(InnerCall::DoneNotAtHand(_)) | None => None,
        };
        // It is over, or was not placed: only its own row says which, and whether a machine had started it.
        let seen = match self.ask_gpu(&gpu::ORDER_READ, None, &OrderRef { order }) {
            InnerCall::Done(said) => read::<OrderSeen>(&said),
            InnerCall::Refused(no) if no.word == gpu::NO_SUCH_ORDER => {
                // That pack says the same of an order whose state it cannot get at. Only of one that no act of this
                // pack ever placed, and that was refused just now, is it sure that nothing started.
                return match refused {
                    Some(word) if !permit.placed => Child::Never(word),
                    _ => Child::CannotTell(words::IN_DOUBT),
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
