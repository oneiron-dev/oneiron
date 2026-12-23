//! One bound job on one card of the pool: a runtime asked for this job alone, or one the pool holds already.
//!
//! A booking gives no authority. The job is the one a lead authorised: the person its ticket names as carrier books
//! it, once, and the ticket's place, request, deadline, cutoff and pinned workload hold here as they do on a machine
//! of the vault, narrowed by the options its lead bound to it. What a pooled card cannot keep (a machine, its device,
//! its disk or a cap the order names, a role's list of workloads, an open network, a machine to itself for a timing) is
//! refused at the booking.
//!
//! A booking waits, is queued on one card, starts there at most once and is over; [`law`] has the only ways it
//! moves. A direct booking asks the pool for a runtime at the one account it names until its time is over, and no
//! refusal sends it to another account. Every other booking takes a card the pool holds and never asks for one: the
//! card its lane has claimed, or a free one when its company's turn comes. A lane is a place, as the Gate judges it.
//!
//! Each row has one writer: a person their booking, their lane's claim and their withdrawal, and the machine that
//! carries the pool the standing, with every want it asks the pool with.

mod floor;
mod law;
#[cfg(test)]
mod tests;

pub use floor::{BookingSeen, CardSeen};

use super::super::body::{Call, answer, bound_ticket, can_access_bound, encode, home_identity};
use super::super::body::{of_its_carrier, part, refuse};
use super::admission::Generation;
use super::pool::{self, Account, Ask, Want};
use super::window::{self, Terms};
use super::{decode, disk, stored};
use crate::forms::{Blocker, CancelRow, DeviceFacts, NETWORK_NONE, OrderState, OrderStateRow};
use crate::forms::{ScopeLaunch, StatusPhase, StopKind, Tool, Wait, WorkloadRow};
use crate::{effects, kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, KindDecl, RowKey, Shape};
use core_pack_api::{Answer, Declaration, Undo, VerbDecl};
use floor::Floor;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::num::NonZeroU64;

/// What every name of a card's booking is under.
pub const CARD: Name = Name::new("gpu.card");

/// The ticket's carrier books its job.
pub const BOOK: Name = Name::new("gpu.card.book");
/// Takes a card the pool holds for one lane alone, at once or not at all.
pub const CLAIM: Name = Name::new("gpu.card.claim");
pub const WITHDRAW: Name = Name::new("gpu.card.withdraw");
/// What the machine that carries the pool has to see to.
pub const DUE: Name = Name::new("gpu.card.due");
/// One booking moves, on what that machine learned of it.
pub const TURN: Name = Name::new("gpu.card.turn");
/// The last word before a job runs, said for its booker.
pub const START: Name = Name::new("gpu.card.start");

pub const BOOKING: Name = Name::new("gpu.card.booking");
pub const CLAIMED: Name = Name::new("gpu.card.claimed");
pub const WITHDRAWN: Name = Name::new("gpu.card.withdrawn");
pub const STANDING: Name = Name::new("gpu.card.standing");

/// The order has a booking, or a machine of the vault has the order.
pub const BOOKED: Name = Name::new("gpu.card.booked");
/// The order asks for something no pooled card can hold it to.
pub const UNFIT: Name = Name::new("gpu.card.unfit");
pub const NO_SUCH_CARD: Name = Name::new("gpu.card.no_such_card");
pub const NO_SUCH_BOOKING: Name = Name::new("gpu.card.no_such_booking");
/// Another claim stands on the card, or a job has it.
pub const BUSY: Name = Name::new("gpu.card.busy");
/// No claim of the job's lane stands on the card for as long as the job needs it.
pub const NO_CLAIM: Name = Name::new("gpu.card.no_claim");
/// The booking does not stand where this word would move it from.
pub const NOT_ITS_TURN: Name = Name::new("gpu.card.not_its_turn");
/// It waits: its order is not placed yet.
pub const NOT_PLACED: Name = Name::new("gpu.card.not_placed");
/// It waits: the pool has no card for it now.
pub const NO_CARD: Name = Name::new("gpu.card.no_card");
/// It is held: its card or its claim ends before the job would.
pub const NO_TIME: Name = Name::new("gpu.card.no_time");
/// It is held: nothing says that its company's files may go to the account.
pub const NO_DATA_GRANT: Name = Name::new("gpu.card.no_data_grant");
/// It is held: it saves its state, and the worker of the card keeps none.
pub const NO_CHECKPOINTS: Name = Name::new("gpu.card.no_checkpoints");
/// It is held: the vault did not let it start for its booker, whose own leave to book is gone, say.
pub const NOT_ALLOWED: Name = Name::new("gpu.card.not_allowed");

const WORDS: [Name; 13] = [
    BOOKED,
    UNFIT,
    NO_SUCH_CARD,
    NO_SUCH_BOOKING,
    BUSY,
    NO_CLAIM,
    NOT_ITS_TURN,
    NOT_PLACED,
    NO_CARD,
    NO_TIME,
    NO_DATA_GRANT,
    NO_CHECKPOINTS,
    NOT_ALLOWED,
];

/// RISKY. `<provider>/<account>` to the companies (hex ids of their worlds) whose work and files may go to a runtime
/// of it. Empty: no job starts on a pooled card.
pub const DATA: Name = Name::new("gpu.card.data");
/// The time a card is needed for beside the job's own: to make it ready, and to bring the files home.
pub const SETUP_MS: Name = Name::new("gpu.card.setup_ms");
/// How long a claim lasts that names no time.
pub const CLAIM_MS: Name = Name::new("gpu.card.claim_ms");
/// How long a job waits for its company's turn when it names no time.
pub const WAIT_MS: Name = Name::new("gpu.card.wait_ms");
/// The longest a job may ask to wait for its company's turn.
pub const WAIT_MAX_MS: Name = Name::new("gpu.card.wait_max_ms");
/// For how long the time a company had on the pool's cards counts against its next turn.
pub const SHARE_MS: Name = Name::new("gpu.card.share_ms");

pub mod defaults {
    const HOUR: i64 = 3_600_000;
    pub const SETUP_MS: i64 = HOUR / 6;
    pub const CLAIM_MS: i64 = 4 * HOUR;
    pub const WAIT_MS: i64 = 24 * HOUR;
    pub const WAIT_MAX_MS: i64 = 168 * HOUR;
    pub const SHARE_MS: i64 = 24 * HOUR;
}

const BOOK_FORM: Name = Name::new("gpu.form.card_book");
const ORDER_FORM: Name = Name::new("gpu.form.card_order");
const CLAIM_FORM: Name = Name::new("gpu.form.card_claim");
const CLAIMED_FORM: Name = Name::new("gpu.form.card_claimed");
const WITHDRAW_FORM: Name = Name::new("gpu.form.card_withdraw");
const STAGE_FORM: Name = Name::new("gpu.form.card_stage");
const DUE_FORM: Name = Name::new("gpu.form.card_due");
const NEXTS_FORM: Name = Name::new("gpu.form.card_nexts");
const TURN_FORM: Name = Name::new("gpu.form.card_turn");
const NEXT_FORM: Name = Name::new("gpu.form.card_next");
const START_FORM: Name = Name::new("gpu.form.card_start");
const BEGUN_FORM: Name = Name::new("gpu.form.card_begun");

/// How a job comes to its card. A card is named by the intent its runtime was asked for under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum How {
    /// A runtime of its own at this account and no other, of the first of these kinds that the grant can pay.
    Direct { account: Account, kinds: Vec<Name> },
    /// The card its lane has claimed, after the jobs that were booked on it before.
    Named { card: Id },
    /// Any free card the pool holds, of one of these kinds, when its company's turn comes.
    Shared {
        kinds: Vec<Name>,
        wait_ms: Option<u64>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Book {
    /// The ticket its lead authorised, and the request it answers: together they name one order.
    pub ticket: Id,
    pub request: Id,
    /// How long the job is thought to run. The card is needed for this, for what its lead thinks, or for the order's
    /// cutoff, whichever is longest.
    pub estimate_ms: u64,
    pub how: How,
}

/// One order's booking, beside the order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Booking {
    pub booker: Id,
    pub at: Moment,
    pub how: How,
    /// The longest of the estimates and the cutoff, and no longer than to the job's end.
    pub work_ms: u64,
    /// The same with the setup: what a runtime is asked, held and paid for.
    pub run_ms: u64,
    /// It starts before this moment or not at all.
    pub until: Moment,
    /// Its order waits, so a direct ask that was refused is made again.
    pub waits: bool,
    pub gpu: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimAsk {
    pub card: Id,
    /// None: the time of [`CLAIM_MS`].
    pub lasts_ms: Option<u64>,
}

/// One lane's claim of a card, from the act that made it. It lies at the lane's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub card: Id,
    pub by: Id,
    pub at: Moment,
    pub until: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Withdraw {
    pub order: Id,
    /// The request the order answers: whoever withdraws a job can name it.
    pub request: Id,
    pub why: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Withdrawal {
    pub by: Id,
    pub at: Moment,
    pub why: String,
}

/// What a card costs, as the pool was given it: the kind that came, not the one that was wanted most.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rate {
    pub account: Account,
    pub kind: Name,
    pub unit: Name,
    pub quantum_ms: u64,
    pub units: u64,
}

impl Rate {
    /// The units of `ms` on the card: every quantum that was begun counts whole.
    pub fn units_of(&self, ms: u64) -> u64 {
        let quanta = ms.div_ceil(self.quantum_ms.max(1));
        quanta.saturating_mul(self.units)
    }
}

/// A job on the card it was started on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub card: Id,
    pub rate: Rate,
    pub at: Moment,
    /// Its worker was told to stop it at this moment, if it still runs then.
    pub until: Moment,
}

/// How a job that ran came to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Exit {
    Code(i32),
    /// Its runner fell silent or could not be reached again.
    RunnerError,
    /// Its card is gone.
    Lost,
}

/// What came home of the files a job returned, each checked against its hash.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Files {
    pub home_bytes: u64,
    /// What did not, by the worker's name for it, with its length.
    pub left: Vec<(String, u64)>,
}

/// Why a job never ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotStarted {
    Withdrawn,
    TimeOver,
    /// The account gave it no runtime that it could start on, and it asks for no other: its order does not wait, or
    /// the last one lacked something it needs ([`Standing::missed`]).
    NoRuntime,
    /// Its lane's claim is over, or too short for it now.
    NoClaim,
    /// Its workload was withdrawn, so nothing of it starts any more.
    WorkloadWithdrawn,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    /// No unit of work is its own. A runtime that was asked for it may have cost units all the same: those are
    /// charges ([`Standing::charges`]).
    DidNotStart(NotStarted),
    Ran {
        run: Run,
        exit: Exit,
        held_ms: u64,
        /// The units of the time it held the card, at the card's rate.
        units: u64,
        /// The strongest stop its worker was asked for while it ran. None: it ended by itself.
        stopped: Option<StopKind>,
        /// None: nobody could say what it left.
        files: Option<Files>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    #[default]
    Waiting,
    /// The card is its own, or its lane's and it stands in line there. Nothing runs.
    Queued {
        card: Id,
    },
    /// It was started, once.
    Started(Run),
    /// It ended, and its card is kept until its files are home.
    Returning {
        run: Run,
        exit: Exit,
        held_ms: u64,
        stopped: Option<StopKind>,
        files: Option<Files>,
    },
    Over {
        at: Moment,
        outcome: Outcome,
    },
}

/// Why nothing was started on a card the job was queued on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Missed {
    /// Its worker was not ready in time.
    NotReady,
    NoGpu,
    /// The card, or the lane's claim of it, ended first or has too little time left.
    Gone,
    /// It was held there for these reasons, and left the card to the others or stayed until the card was too short.
    Held(Vec<Blocker>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Miss {
    pub card: Id,
    pub at: Moment,
    pub why: Missed,
}

/// What one runtime of a direct booking cost, as its issuer settled it: the whole runtime, whatever ran there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Charge {
    pub card: Id,
    pub rate: Rate,
    pub held_ms: u64,
    pub charged: u64,
    pub evidence: Id,
    pub receipt: Id,
}

/// Where a booking stands: one row beside it, which the machine that carries the pool writes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Standing {
    pub stage: Stage,
    /// Why it is not further.
    pub blocked: Vec<Blocker>,
    /// How many times the pool was asked for a runtime of its own.
    pub asks: u32,
    /// The last miss at each card.
    pub missed: Vec<Miss>,
    pub charges: Vec<Charge>,
}

/// What the worker of a card shows, and what it holds a job to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    /// The scopes whose form of a job it reads. It runs nothing else.
    pub scope_forms: Vec<Name>,
    /// The bounds it enforces, by the names a workload requires them under.
    pub enforces: Vec<Name>,
    pub threads: u32,
    pub memory_mib: u64,
    pub disk_mib: u64,
    pub tools: Vec<Tool>,
    pub devices: Vec<DeviceFacts>,
    /// It keeps the state a job saves.
    pub checkpoints: bool,
}

/// What the carrying machine learned of one booking.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Word {
    /// Nothing: the rows alone may move it.
    Look,
    Missed {
        card: Id,
        why: Missed,
    },
    /// The vault did not let it start there for its booker.
    Barred {
        card: Id,
    },
    Ended {
        exit: Exit,
        held_ms: u64,
        /// The strongest stop its worker was asked for while it ran.
        stopped: Option<StopKind>,
    },
    Returned(Files),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub generation: Generation,
    pub order: Id,
    pub word: Word,
}

/// What the carrying machine sees to for one booking.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Next {
    pub order: Id,
    pub place: Place,
    pub booking: Booking,
    pub stage: Stage,
    /// A [`Word::Look`] would move it or write down what is new.
    pub moves: bool,
    /// It is queued and next on its card: it starts as soon as the worker there is ready.
    pub first: bool,
    /// Its people want no more of it, or its time is over. While it runs, its worker is asked for this stop.
    pub stop: Option<StopKind>,
    /// The files it may return, while they are to come home.
    pub outputs: Vec<String>,
    /// Runtimes of its own that are of no more use to it.
    pub let_go: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Start {
    pub generation: Generation,
    pub order: Id,
    pub card: Id,
    pub facts: Facts,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Begun {
    /// It was not started: each reason is something the card does not have or nobody has allowed.
    Held(Vec<Blocker>),
    /// It is written down as started, and this is all the worker is told of it.
    Go(ScopeLaunch),
}

pub(super) fn walk(w: &mut impl core_pack_api::FormWalker) {
    w.form::<Book>(BOOK_FORM);
    w.form::<Id>(ORDER_FORM);
    w.form::<ClaimAsk>(CLAIM_FORM);
    w.form::<Claim>(CLAIMED_FORM);
    w.form::<Withdraw>(WITHDRAW_FORM);
    w.form::<Stage>(STAGE_FORM);
    w.form::<Generation>(DUE_FORM);
    w.form::<Vec<Next>>(NEXTS_FORM);
    w.form::<Turn>(TURN_FORM);
    w.form::<Next>(NEXT_FORM);
    w.form::<Start>(START_FORM);
    w.form::<Begun>(BEGUN_FORM);
}

pub(super) fn declare(d: &mut Declaration) {
    let write = |name, input, output, undo| {
        let fx = [effects::ROWS];
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &fx)
    };
    let table = |name: &Name| KindDecl::new(name.clone(), name.clone(), Shape::Table);
    d.kinds
        .extend([BOOKING, CLAIMED, WITHDRAWN, STANDING].iter().map(table));
    d.kinds
        .iter_mut()
        .find(|kind| kind.name == kinds::ORDER)
        .expect("order kind")
        .erased_with
        .extend([BOOKING, WITHDRAWN, STANDING]);
    d.verbs.extend([
        write(BOOK, BOOK_FORM, ORDER_FORM, Undo::ByVerb { verb: WITHDRAW }),
        // A claim ends by itself.
        write(CLAIM, CLAIM_FORM, CLAIMED_FORM, Undo::Unstated).calling(
            core_pack_api::gate_facts::PORT,
            core_pack_api::gate_facts::HOME_IDENTITY,
        ),
        // A withdrawn job is not booked again: its lead authorises another.
        write(WITHDRAW, WITHDRAW_FORM, STAGE_FORM, Undo::OneWay)
            .calling(crate::ports::TALK_ROOM, crate::ports::TALK_ROOM_STANDING),
        VerbDecl::read(DUE, DUE_FORM, NEXTS_FORM),
        write(TURN, TURN_FORM, NEXT_FORM, Undo::Unstated).calling(
            core_pack_api::gate_facts::PORT,
            core_pack_api::gate_facts::METER_SETTLEMENT,
        ),
        // The machine starts a job for its booker, so the booker's own leave to book must stand then.
        VerbDecl {
            power: BOOK,
            ..write(START, START_FORM, BEGUN_FORM, Undo::Unstated)
        },
    ]);
    d.direct_only
        .extend([BOOK, CLAIM, WITHDRAW, DUE, TURN, START]);
    d.words.error_words.extend(WORDS);
    d.keys.extend(declared_keys());
}

fn declared_keys() -> Vec<KeyDecl> {
    use CompareRule::{NotComparable, SmallerIsStricter, SubsetPerEntryIsStricter};
    let int = |name, value, rule| KeyDecl::new(name, Value::Int(value), Value::Int(value), rule);
    let nobody = || Value::Map(Default::default());
    vec![
        KeyDecl::new(DATA, nobody(), nobody(), SubsetPerEntryIsStricter).risky(),
        int(SETUP_MS, defaults::SETUP_MS, NotComparable),
        int(CLAIM_MS, defaults::CLAIM_MS, SmallerIsStricter),
        int(WAIT_MS, defaults::WAIT_MS, SmallerIsStricter),
        int(WAIT_MAX_MS, defaults::WAIT_MAX_MS, SmallerIsStricter),
        int(SHARE_MS, defaults::SHARE_MS, NotComparable),
    ]
}

pub(super) fn call(name: &Name, c: &Call) -> Option<Result<Answer, Refusal>> {
    name.is_under(&CARD).then(|| verb(c, name))
}

fn verb(c: &Call, name: &Name) -> Result<Answer, Refusal> {
    match name {
        n if n == &BOOK => book(c),
        n if n == &CLAIM => claim(c),
        n if n == &WITHDRAW => withdraw(c),
        n if n == &DUE => due(c),
        n if n == &TURN => turn(c),
        n if n == &START => start(c),
        _ => Err(refuse(words::NO_SUCH_ENTRY, "no such entry of a card")),
    }
}

pub fn booking_key(order: Id) -> RowKey {
    part(BOOKING, order, &[])
}

pub fn standing_key(order: Id) -> RowKey {
    part(STANDING, order, &[])
}

fn withdrawn_key(order: Id) -> RowKey {
    part(WITHDRAWN, order, &[])
}

/// The want a direct booking asks the pool with for the `n`th time.
fn want_id(order: Id, n: u32) -> Id {
    Id::of(purposes::CARD_WANT, &[order.as_bytes(), &n.to_be_bytes()])
}

fn after(at: Moment, ms: u64) -> Moment {
    Moment(at.0.saturating_add(ms))
}

fn shape(why: &str) -> Refusal {
    refuse(words::REQUEST_SHAPE, why)
}

fn no_such_booking() -> Refusal {
    refuse(NO_SUCH_BOOKING, "no such booking at this place")
}

/// The ticket's carrier books the order the ticket names. It may do so before the order is placed, and then no
/// machine of the vault is ever offered it.
fn book(c: &Call) -> Result<Answer, Refusal> {
    let Book {
        ticket,
        request,
        estimate_ms,
        how,
    } = c.args()?;
    let (order, ticket) = of_its_carrier(c, ticket, request)?;
    let booked = |why: &str| refuse(BOOKED, why);
    let key = booking_key(order);
    if c.view.get(&key).is_some() {
        return Err(booked("the order has a booking: one order has one"));
    }
    let state_key = part(kinds::ORDER_STATE, order, &[]);
    let state: Option<OrderStateRow> = stored(c, &state_key)?;
    let is_open = |row: &OrderStateRow| matches!(row.state, OrderState::Open { .. });
    if !state.as_ref().is_none_or(is_open) || !c.placements(order).is_empty() {
        return Err(booked(
            "a machine of the vault had the order, or it is closed",
        ));
    }
    let asked = &ticket.order;
    let pinned: Option<WorkloadRow> = c.row(&RowKey::by_id(kinds::WORKLOAD, asked.workload));
    let WorkloadRow { pin, withdrawn } =
        pinned.ok_or_else(|| refuse(words::NO_SUCH_WORKLOAD, "no such workload here"))?;
    if withdrawn {
        return Err(refuse(
            words::WORKLOAD_WITHDRAWN,
            "the workload was withdrawn",
        ));
    }
    let left = window::left(c, order, &ticket)?;
    let request = asked.request.as_ref().unwrap_or(&pin.request);
    let limits = &asked.limits;
    // A role names a list of workloads that the issuer keeps for each machine of the vault, and for no other.
    let named = !limits.machines.is_empty()
        || !limits.devices.is_empty()
        || !limits.caps.is_empty()
        || !asked.wishes.role.is_empty()
        || asked.wishes.warm.iter().any(|input| !input.is_cache)
        || !disk::named(&pin.require).is_empty()
        || left.needs_storage;
    if named || request.whole_machine || pin.network != NETWORK_NONE {
        return Err(refuse(
            UNFIT,
            "no pooled card keeps a limit to the vault's machines or their disks, a role's list, a timing or an open \
             network",
        ));
    }
    let now = c.cx.at;
    // At its end the job is over, finished or not, so no card is needed for longer.
    let work_ms = estimate_ms
        .max(left.estimate_ms.map_or(0, NonZeroU64::get))
        .max(left.cutoff_ms.unwrap_or(0))
        .min(left.end.0.saturating_sub(now.0));
    let run_ms = work_ms.saturating_add(c.setting_int(&SETUP_MS, defaults::SETUP_MS));
    let latest = Moment(ticket.deadline.0.saturating_sub(work_ms));
    let mut until = latest.min(left.end);
    let waits = match left.wait {
        Wait::Until(at) => {
            until = until.min(at);
            true
        }
        // It takes what one fresh reading of the pool shows, or nothing.
        Wait::No | Wait::Open => {
            let stale_ms = pool::defaults::READING_STALE_MS;
            until = until.min(after(now, c.setting_int(&pool::READING_STALE_MS, stale_ms)));
            false
        }
    };
    if let How::Shared { wait_ms, .. } = &how {
        let ceiling = c.setting_int(&WAIT_MAX_MS, defaults::WAIT_MAX_MS);
        let usual = c.setting_int(&WAIT_MS, defaults::WAIT_MS).min(ceiling);
        let wait = wait_ms.unwrap_or(usual);
        if wait > ceiling {
            return Err(shape("a job may not wait this long for its company's turn"));
        }
        until = until.min(after(now, wait));
    }
    if work_ms == 0 || until <= now {
        return Err(refuse(
            words::WAIT_OVER,
            "no time is left in which the job could start",
        ));
    }
    let booking = Booking {
        booker: ticket.target.carrier,
        at: now,
        how,
        work_ms,
        run_ms,
        until,
        waits,
        gpu: request.devices.iter().any(|claim| claim.count > 0),
    };
    suits(c, &booking)?;
    let batch = pool::expect_as_read(c, Batch::new(), state_key);
    Ok(Answer {
        batch: c.put_as_read(batch, c.draft(key, &booking)?),
        ..answer(&order)
    })
}

/// Whether the way the job is to come to a card can lead to one.
fn suits(c: &Call, booking: &Booking) -> Result<(), Refusal> {
    let distinct = |kinds: &[Name]| {
        let once: BTreeSet<&Name> = kinds.iter().collect();
        if once.is_empty() || once.len() != kinds.len() {
            return Err(shape(
                "a booking names distinct kinds of card, one at least",
            ));
        }
        Ok(())
    };
    match &booking.how {
        How::Direct { kinds, .. } => {
            distinct(kinds)?;
            let ask = own_ask(booking).ok_or_else(|| shape("a direct booking asks"))?;
            if pool::has_a_price(c, &ask) {
                return Ok(());
            }
            Err(refuse(
                pool::NOT_PERMITTED,
                "the allowlist does not name the account, or no rate says what a kind costs there",
            ))
        }
        How::Shared { kinds, .. } => distinct(kinds),
        How::Named { card } => {
            let floor = Floor::load(c)?;
            if floor.claimed_for(*card, &c.cx.place, booking.run_ms) {
                return Ok(());
            }
            Err(refuse(
                NO_CLAIM,
                "no claim of this lane stands on the card for as long as the job needs it",
            ))
        }
    }
}

/// What a direct booking asks the pool for. Every ask names its one account.
fn own_ask(booking: &Booking) -> Option<Ask> {
    let How::Direct { account, kinds } = &booking.how else {
        return None;
    };
    Some(Ask {
        kinds: kinds.clone(),
        run_ms: booking.run_ms,
        until: booking.until,
        kept: false,
        account: Some(account.clone()),
    })
}

/// Takes a card for the lane whose place the call is made at. A card that is taken is refused at once, and no claim
/// begins later than now. One machine takes every claim, so no two claims ever cross.
fn claim(c: &Call) -> Result<Answer, Refusal> {
    let ClaimAsk { card, lasts_ms } = c.args()?;
    let by = pool::booker(c)?;
    let (_, here) = home_identity(c)?;
    if pool::registered(c).is_none_or(|(machine, _)| machine != here) {
        return Err(refuse(
            pool::NOT_THE_CARRIER,
            "a card is claimed at the machine that carries the pool",
        ));
    }
    let lasts = lasts_ms.unwrap_or_else(|| c.setting_int(&CLAIM_MS, defaults::CLAIM_MS));
    if lasts == 0 {
        return Err(shape("a claim lasts some time"));
    }
    let floor = Floor::load(c)?;
    let Some(free_until) = floor.held_until(card) else {
        return Err(refuse(NO_SUCH_CARD, "the pool holds no such card now"));
    };
    if floor.is_taken(card) {
        return Err(refuse(
            BUSY,
            "another claim stands on the card, or a job has it",
        ));
    }
    let claim = Claim {
        card,
        by,
        at: c.cx.at,
        until: after(c.cx.at, lasts).min(free_until),
    };
    let key = part(CLAIMED, card, c.cx.act.as_bytes());
    let batch = pool::expect_as_read(c, Batch::new(), RowKey::by_id(pool::ASSIGNMENT, card));
    Ok(Answer {
        batch: c.put_as_read(batch, c.draft(key, &claim)?),
        ..answer(&claim)
    })
}

/// The job's lead of now or its carrier takes it back, at its own place, by its order and the request it answers. It
/// answers where the job stood: one that runs is over only when its worker has stopped it.
fn withdraw(c: &Call) -> Result<Answer, Refusal> {
    let Withdraw {
        order,
        request,
        why,
    } = c.args()?;
    let by = pool::booker(c)?;
    let path = bound_ticket(c, order)
        .map(|ticket| ticket.target)
        .filter(|path| path.place == c.cx.place && path.request == request)
        .ok_or_else(no_such_booking)?;
    let is_booked = c.row::<Booking>(&booking_key(order)).is_some();
    if !is_booked || !(path.carrier == by || can_access_bound(c, order)?) {
        return Err(no_such_booking());
    }
    if why.trim().is_empty() {
        return Err(shape("a withdrawal says why"));
    }
    let standing: Standing = stored(c, &standing_key(order))?.unwrap_or_default();
    if standing.is_over() {
        return Err(refuse(words::ORDER_CLOSED, "the booking is over"));
    }
    let key = withdrawn_key(order);
    let mut done = answer(&standing.stage);
    if c.view.get(&key).is_none() {
        let at = c.cx.at;
        done.batch = c.put_as_read(Batch::new(), c.draft(key, &Withdrawal { by, at, why })?);
    }
    Ok(done)
}

fn due(c: &Call) -> Result<Answer, Refusal> {
    pool::by_the_carrier(c, c.args()?)?;
    let floor = Floor::load(c)?;
    let mut nexts = Vec::new();
    for one in &floor.bookings {
        let over = one.standing.is_over();
        // Only a runtime of its own may still have to be let go of or settled.
        if over && one.standing.asks == 0 {
            continue;
        }
        let next = floor.next(c, one)?;
        if !over || next.moves || !next.let_go.is_empty() {
            nexts.push(next);
        }
    }
    Ok(answer(&nexts))
}

fn turn(c: &Call) -> Result<Answer, Refusal> {
    let Turn {
        generation,
        order,
        word,
    } = c.args()?;
    pool::by_the_carrier(c, generation)?;
    let mut floor = Floor::load(c)?;
    let mut one = floor.at(order, &c.cx.place)?;
    let asks = one.standing.asks;
    one.standing
        .turn(&one.booking, &floor.sight(c, &one)?, word)?;
    one.standing.charges.extend(floor.settled(c, &one)?);
    let mut batch = Batch::new();
    if one.standing.asks > asks
        && let Some(ask) = own_ask(&one.booking)
    {
        let want = Want {
            booker: one.booking.booker,
            at: c.cx.at,
            ask,
            dropped: false,
        };
        let key = RowKey::by_id(pool::WANT, want_id(order, one.standing.asks));
        batch = c.put_as_read(batch, c.draft(key, &want)?);
    } else if let Some((key, want)) = floor.idle_want(c, &one)? {
        batch = pool::put(c, batch, key, &want)?;
    }
    batch = pool::put(c, batch, standing_key(order), &one.standing)?;
    floor.replace(one.clone());
    Ok(Answer {
        batch,
        ..answer(&floor.next(c, &one)?)
    })
}

/// Starts a queued job, once. Whatever the card lacks or nobody has allowed holds the job, and the reasons are written
/// down: it is never started under less.
fn start(c: &Call) -> Result<Answer, Refusal> {
    let Start {
        generation,
        order,
        card,
        facts,
    } = c.args()?;
    pool::by_the_carrier(c, generation)?;
    let floor = Floor::load(c)?;
    let mut one = floor.at(order, &c.cx.place)?;
    let for_its_booker = c.cx.for_whom.person_id() == Some(one.booking.booker);
    if !for_its_booker || !floor.may_start(c, &one, card)? {
        return Err(refuse(
            NOT_ITS_TURN,
            "the job is not to be started on this card now",
        ));
    }
    let begun = match floor.launch(c, &one, card, &facts)? {
        Ok((run, job)) => {
            one.standing.start(run)?;
            Begun::Go(job)
        }
        Err(blocked) => {
            one.standing.hold(&one.booking, c.cx.at, blocked.clone());
            Begun::Held(blocked)
        }
    };
    let mut batch = Batch::new();
    for key in [
        withdrawn_key(order),
        part(kinds::CANCEL, order, &[]),
        RowKey::by_id(pool::ASSIGNMENT, card),
    ] {
        batch = pool::expect_as_read(c, batch, key);
    }
    Ok(Answer {
        output: encode(&begun),
        batch: pool::put(c, batch, standing_key(order), &one.standing)?,
        ..Answer::default()
    })
}

/// The state of an order that is booked on the pool: open while its booking stands, and closed by how that ended.
/// None: it has no booking, and the vault's machines may have it.
pub(crate) fn state_of(c: &Call, order: Id) -> Result<Option<OrderState>, Refusal> {
    if c.view.get(&booking_key(order)).is_none() {
        return Ok(None);
    }
    let Standing { stage, blocked, .. } = stored(c, &standing_key(order))?.unwrap_or_default();
    let Stage::Over { at, outcome } = stage else {
        let blocked = [blocked, vec![crate::blocker::because(BOOKED, None)]].concat();
        let earliest = crate::blocker::earliest(&blocked);
        return Ok(Some(OrderState::Open { blocked, earliest }));
    };
    let end = Terms::of(c, order).and_then(|terms| terms.end());
    let why = match outcome {
        _ if floor::stop_of(c, order)?.is_some() => return Ok(Some(OrderState::Cancelled)),
        Outcome::Ran {
            exit: Exit::Code(0),
            files: Some(files),
            ..
        } if files.left.is_empty() => return Ok(Some(OrderState::Done)),
        Outcome::Ran {
            exit: Exit::Code(0),
            ..
        } => words::OUTPUT_GONE,
        Outcome::Ran {
            exit: Exit::Code(_),
            ..
        } => words::EXITED,
        Outcome::Ran { .. } => words::LOST,
        Outcome::DidNotStart(NotStarted::TimeOver) if end.is_some_and(|end| end <= at) => {
            words::END_PASSED
        }
        Outcome::DidNotStart(NotStarted::TimeOver) => words::WAIT_OVER,
        Outcome::DidNotStart(NotStarted::WorkloadWithdrawn) => words::WORKLOAD_WITHDRAWN,
        Outcome::DidNotStart(_) => words::NEVER_STARTED,
    };
    Ok(Some(OrderState::GivenUp { why }))
}

/// How a booked job came to run. None: its order has no booking, or it never started.
pub(crate) fn run_of(c: &Call, order: Id) -> Option<Run> {
    let standing: Standing = stored(c, &standing_key(order)).ok()??;
    standing.run().cloned()
}

/// How a booked job stands from its start until its files are home, and for how long it may still run. None: the state
/// of its order says it all.
pub(crate) fn told(c: &Call, order: Id) -> Result<Option<(StatusPhase, u64)>, Refusal> {
    let standing: Standing = stored(c, &standing_key(order))?.unwrap_or_default();
    Ok(match &standing.stage {
        Stage::Started(run) => {
            let phase = match floor::stop_due(c, order, &standing)? {
                Some(_) => StatusPhase::Stopping,
                None => StatusPhase::Running,
            };
            Some((phase, run.until.0.saturating_sub(c.cx.at.0)))
        }
        Stage::Returning { .. } => Some((StatusPhase::Ended, 0)),
        Stage::Waiting | Stage::Queued { .. } | Stage::Over { .. } => None,
    })
}

/// The cancel of a booked order that is over, with what became of the stop. The request alone ended a job that never
/// ran; one that ran was ended by the strongest stop its worker was asked for, if there was any.
pub(crate) fn after_its_end(c: &Call, order: Id, cancel: CancelRow) -> Result<CancelRow, Refusal> {
    let standing: Standing = stored(c, &standing_key(order))?.unwrap_or_default();
    let (sent, ended_by) = match standing.stage {
        Stage::Over {
            outcome: Outcome::Ran { stopped, .. },
            ..
        } => (stopped, stopped),
        _ => (None, Some(cancel.kind)),
    };
    Ok(CancelRow {
        sent,
        ended_by,
        ..cancel
    })
}

/// Whether the pool still has the order: a cancel is then written down, and the order closes when the job is over.
pub(crate) fn stands(c: &Call, order: Id) -> Result<bool, Refusal> {
    let state = state_of(c, order)?;
    Ok(state.is_some_and(|state| matches!(state, OrderState::Open { .. })))
}

/// The cards, and the bookings at the places that are `mine`: every one that stands, and the newest `history` of
/// those that are over.
pub(super) fn seen(
    c: &Call,
    mine: impl Fn(&Place) -> bool,
    history: usize,
) -> Result<(Vec<CardSeen>, Vec<BookingSeen>), Refusal> {
    Ok(Floor::load(c)?.seen(mine, history))
}
