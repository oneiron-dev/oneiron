//! The only ways a booking moves, who has the next free card, and what keeps a job off a card: values in, values out.
//! Nothing here reads a row, a Setting or a clock.

use super::*;
use crate::{blocker, device, scope_bounds};
use std::collections::BTreeMap;

/// How long a job leaves a card to the others after it was not started there.
const REST_MS: u64 = 600_000;

/// What the pool has for a booking that waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Offer {
    /// It is queued on this card from now on.
    Card(Id),
    Wait(Vec<Blocker>),
    /// It may ask for a runtime of its own, at its own account.
    Ask,
    /// There will be none.
    Never(NotStarted),
}

/// What stands around a booking at one moment.
#[derive(Clone, Debug)]
pub(super) struct Sight {
    pub now: Moment,
    /// Why nothing of the job starts any more, whatever the pool has for it.
    pub over: Option<NotStarted>,
    pub offer: Offer,
    /// The card it has is attached, with time enough for the job, and its lane's claim stands if it came by one.
    pub card_stands: bool,
    /// The card it runs on is attached.
    pub attached: bool,
}

fn not_there() -> Refusal {
    refuse(
        NOT_ITS_TURN,
        "the booking does not stand where this word moves it from",
    )
}

impl Standing {
    /// One word of the carrying machine, or a look when it has none. A word that does not fit where the booking
    /// stands is refused, so none is taken twice.
    pub(super) fn turn(
        &mut self,
        booking: &Booking,
        sight: &Sight,
        word: Word,
    ) -> Result<(), Refusal> {
        match (word, &mut self.stage) {
            (Word::Look, _) => {}
            // What the pool had for it was read before this miss: the next look finds it another card.
            (Word::Missed { card, why }, Stage::Queued { card: at }) if *at == card => {
                self.miss(card, sight.now, why);
                return Ok(());
            }
            (Word::Barred { card }, Stage::Queued { card: at }) if *at == card => {
                let why = vec![blocker::because(NOT_ALLOWED, None)];
                self.hold(booking, sight.now, why);
                return Ok(());
            }
            (
                Word::Ended {
                    exit,
                    held_ms,
                    stopped,
                },
                Stage::Started(run),
            ) => {
                let most = sight.now.0.saturating_sub(run.at.0);
                self.stage = Stage::Returning {
                    run: run.clone(),
                    exit,
                    held_ms: held_ms.min(most),
                    stopped,
                    files: None,
                };
            }
            (Word::Returned(came), Stage::Returning { files, .. }) => *files = Some(came),
            _ => return Err(not_there()),
        }
        self.look(booking, sight);
        Ok(())
    }

    fn look(&mut self, booking: &Booking, sight: &Sight) {
        let now = sight.now;
        let late = (now >= booking.until).then_some(NotStarted::TimeOver);
        let is_idle = matches!(self.stage, Stage::Waiting | Stage::Queued { .. });
        if let Some(why) = sight.over.or(late).filter(|_| is_idle) {
            return self.never(now, why);
        }
        match &self.stage {
            Stage::Queued { card } if !sight.card_stands => {
                let why = match self.blocked.is_empty() {
                    true => Missed::Gone,
                    false => Missed::Held(self.blocked.clone()),
                };
                self.miss(*card, now, why);
            }
            Stage::Waiting => match &sight.offer {
                Offer::Card(card) => {
                    self.stage = Stage::Queued { card: *card };
                    self.blocked.clear();
                }
                Offer::Wait(why) => self.blocked.clone_from(why),
                Offer::Ask => {
                    self.asks += 1;
                    self.blocked = vec![blocker::because(NO_CARD, None)];
                }
                Offer::Never(why) => self.never(now, *why),
            },
            Stage::Returning {
                run,
                exit,
                held_ms,
                stopped,
                files,
            } => {
                let home = files.as_ref().is_some_and(|files| files.left.is_empty());
                // The card was got for this long. What is not home by then stays away.
                let over = now >= after(run.at, booking.run_ms);
                if home || over || !sight.attached || *exit == Exit::Lost {
                    let outcome = Outcome::Ran {
                        units: run.rate.units_of(*held_ms),
                        run: run.clone(),
                        exit: *exit,
                        held_ms: *held_ms,
                        stopped: *stopped,
                        files: files.clone(),
                    };
                    self.stage = Stage::Over { at: now, outcome };
                }
            }
            Stage::Queued { .. } | Stage::Started(_) | Stage::Over { .. } => {}
        }
    }

    /// The one way a job comes to run: from the card it is queued on, and out of that stage for good.
    pub(super) fn start(&mut self, run: Run) -> Result<(), Refusal> {
        if self.stage != (Stage::Queued { card: run.card }) {
            return Err(not_there());
        }
        self.stage = Stage::Started(run);
        self.blocked.clear();
        Ok(())
    }

    /// The job was not started for these reasons, and keeps no other job waiting while they stand. It stays on a
    /// card of its own; on its lane's it lets the others in line pass; and one it had by its company's turn it gives
    /// back.
    pub(super) fn hold(&mut self, booking: &Booking, at: Moment, why: Vec<Blocker>) {
        if let Stage::Queued { card } = self.stage {
            let held = Missed::Held(why.clone());
            match booking.how {
                How::Direct { .. } => {}
                How::Named { .. } => self.note(card, at, held),
                How::Shared { .. } => self.miss(card, at, held),
            }
        }
        self.blocked = why;
    }

    fn miss(&mut self, card: Id, at: Moment, why: Missed) {
        self.note(card, at, why);
        self.stage = Stage::Waiting;
        self.blocked = vec![blocker::because(NO_CARD, None)];
    }

    fn note(&mut self, card: Id, at: Moment, why: Missed) {
        self.missed.retain(|miss| miss.card != card);
        self.missed.push(Miss { card, at, why });
    }

    fn never(&mut self, at: Moment, why: NotStarted) {
        let outcome = Outcome::DidNotStart(why);
        self.stage = Stage::Over { at, outcome };
        self.blocked.clear();
    }

    pub(super) fn has_missed(&self, card: Id) -> bool {
        self.missed.iter().any(|miss| miss.card == card)
    }

    /// Whether it was not started on the card a short while ago. The others go first there for that time, and then
    /// it has its place again by its age.
    pub(super) fn rests_from(&self, card: Id, now: Moment) -> bool {
        let rests = |miss: &Miss| miss.card == card && now < after(miss.at, REST_MS);
        self.missed.iter().any(rests)
    }

    /// Whether the last card lacked something the job needs. Another runtime at the account would lack it too, and
    /// cost units all the same.
    pub(super) fn is_unserved(&self) -> bool {
        self.missed.last().is_some_and(|miss| match &miss.why {
            Missed::NoGpu => true,
            Missed::Held(why) => !why.iter().all(may_clear),
            Missed::NotReady | Missed::Gone => false,
        })
    }

    pub(super) fn is_over(&self) -> bool {
        matches!(self.stage, Stage::Over { .. })
    }

    /// How it came to run, if it did.
    pub(super) fn run(&self) -> Option<&Run> {
        match &self.stage {
            Stage::Waiting | Stage::Queued { .. } => None,
            Stage::Started(run) | Stage::Returning { run, .. } => Some(run),
            Stage::Over { outcome, .. } => match outcome {
                Outcome::DidNotStart(_) => None,
                Outcome::Ran { run, .. } => Some(run),
            },
        }
    }

    /// The card it has now, or had to the end.
    pub(super) fn card(&self) -> Option<Id> {
        match &self.stage {
            Stage::Queued { card } => Some(*card),
            _ => self.run().map(|run| run.card),
        }
    }

    /// Whether a runtime of its own is of no more use to it: nothing of it runs there, and all that ran there is
    /// home. A runtime that still has a file of the job is left to its own end.
    pub(super) fn is_done_with(&self, card: Id) -> bool {
        self.card() != Some(card)
            || matches!(&self.stage, Stage::Over { outcome: Outcome::Ran { files: Some(files), .. }, .. }
                if files.left.is_empty())
    }
}

/// A job that waits for its company's turn, with the free cards it could run on.
#[derive(Clone, Debug)]
pub(super) struct Waiter {
    pub order: Id,
    pub company: Id,
    pub at: Moment,
    pub run_ms: u64,
    pub fits: Vec<Id>,
}

/// Gives each free card, in this order, to the company that had the least time on the pool's cards, and there to
/// the job that has waited longest. `had`: that time, by company. The answer is by job.
pub(super) fn share_out(
    free: &[Id],
    waiters: &[Waiter],
    mut had: BTreeMap<Id, u64>,
) -> BTreeMap<Id, Id> {
    let mut given = BTreeMap::new();
    for card in free {
        let can = |one: &&Waiter| one.fits.contains(card) && !given.contains_key(&one.order);
        let time = |one: &Waiter| had.get(&one.company).copied().unwrap_or(0);
        let next = waiters
            .iter()
            .filter(can)
            .min_by_key(|one| (time(one), one.at, one.order));
        if let Some(one) = next {
            let time = had.entry(one.company).or_default();
            *time = time.saturating_add(one.run_ms);
            given.insert(one.order, *card);
        }
    }
    given
}

/// Whether the reason lies in the vault's rows, where it may clear while the job waits. Any other is something that a
/// card or its worker lacks, or that the job's booker does.
fn may_clear(why: &Blocker) -> bool {
    let of_the_rows = [
        pool::NOT_PERMITTED,
        NO_DATA_GRANT,
        NO_TIME,
        NOT_PLACED,
        words::AFTER_ORDER,
        words::ORDER_HELD,
        words::WINDOW_CLOSED,
    ];
    of_the_rows.contains(&why.word)
}

/// A job and the card it is to start on.
pub(super) struct Fit<'a> {
    pub pin: &'a crate::forms::WorkloadPin,
    pub request: &'a crate::forms::Request,
    pub facts: &'a Facts,
    /// The allowlist names the account now, and the line that pays there.
    pub permitted: bool,
    pub data_may_go: bool,
    /// The card, and the claim it is had under, outlast the job.
    pub has_time: bool,
}

/// The devices the job gets, or everything that stands between it and the card: policy, isolation, the card, its
/// GPU, the leave for its data and its checkpoints, in this order.
pub(super) fn fits(fit: &Fit) -> Result<Vec<String>, Vec<Blocker>> {
    let Fit {
        pin,
        request,
        facts,
        ..
    } = fit;
    let reads_it = facts.scope_forms.contains(&pin.scope_form);
    let least = scope_bounds::meets_minimum_contract(&facts.enforces);
    let required = scope_bounds::required_of(pin);
    let bound = scope_bounds::missing(&facts.enforces, &required).is_empty();
    let room = facts.threads >= request.threads
        && facts.memory_mib >= request.memory_mib
        && facts.disk_mib >= request.disk_mib;
    let has = |tool: &Tool| {
        let mut named = facts.tools.iter().filter(|here| here.name == tool.name);
        named.any(|here| tool.version.is_empty() || here.version == tool.version)
    };
    let devices = device::place_devices(request, &facts.devices, &[]);
    let of_the_job = [
        (fit.permitted, pool::NOT_PERMITTED, Some(pool::ACCOUNTS)),
        (reads_it && least, words::NO_SCOPE, None),
        (bound, words::BOUND_MISSING, None),
        (fit.has_time, NO_TIME, None),
        (room, words::ABOVE_CEILING, None),
        (request.tools.iter().all(has), words::NO_TOOL, None),
    ];
    let keeps = !pin.resumable || facts.checkpoints;
    let of_its_files = [
        (fit.data_may_go, NO_DATA_GRANT, Some(DATA)),
        (keeps, NO_CHECKPOINTS, None),
    ];
    let not = |(holds, word, key): (bool, Name, Option<Name>)| {
        let because = blocker::because(word, None);
        (!holds).then_some(Blocker { key, ..because })
    };
    let mut why: Vec<Blocker> = of_the_job.into_iter().filter_map(not).collect();
    why.extend(devices.as_ref().err().into_iter().flatten().cloned());
    why.extend(of_its_files.into_iter().filter_map(not));
    match devices {
        Ok(devices) if why.is_empty() => Ok(devices),
        _ => Err(why),
    }
}
