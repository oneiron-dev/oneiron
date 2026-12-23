//! When a job its lead authorised may start.
//!
//! A lead can bind options to a ticket, in the act that authorises it: the job's kind, how long it is thought to run,
//! whether it waits for the daily hours, the moment it is over, the storage it needs, the machines it never runs on,
//! and the most it waits and runs. They stand in one row beside the order, under the digest of the whole ticket, and
//! only ever narrow what the ticket says. The kinds a Setting lists wait for the hours, and hold no device and no
//! money meanwhile. One rule answers the redemption, every placing pass, and the serving machine before a launch.

use super::super::body::{Call, bound_ticket, encode, part, refuse, ticket_anywhere};
use super::disk::serves;
use super::read_head_unchecked;
use crate::forms::{
    Blocker, Difficulty, DispatchSeen, JobTicket, OrderRow, PlaceArgs, ReturnPath, Wait,
    WorkloadRow,
};
use crate::{blocker, kinds, words};
use core_pack_api::Declaration;
use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Expected, KindDecl, RowKey, Shape};
use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU64;

/// The options bound with a ticket, beside its binding. Written once, by the act that authorises the ticket.
pub const OPTIONS: Name = Name::new("gpu.job_options");
/// That an order's start was put off to the hours, and that this wait ended: a row each, written once.
pub const FACTS: Name = Name::new("gpu.job_window");

/// The kinds of job that wait for the daily hours. Empty, the default: every job is urgent.
pub const DEFERRED_KINDS: Name = Name::new("gpu.window.kinds");
/// The daily hours in Japan: `opens` and `closes`, each a text `HH:MM`.
pub const HOURS: Name = Name::new("gpu.window.hours");
/// How long a job is taken to run when its lead gives no estimate.
pub const ESTIMATE_MS: Name = Name::new("gpu.window.estimate_ms");
pub const ESTIMATE_MS_DEFAULT: i64 = 3_600_000;

const MINUTE: u64 = 60_000;
const DAY: u64 = 24 * 60 * MINUTE;
/// Japan is nine hours ahead of UTC all year.
const JAPAN: u64 = 9 * 60 * MINUTE;

/// What stands before options in a frame. Its first byte is no length of a caller's key, which holds one byte at
/// least, so neither is ever read as the other.
pub(crate) const TAG: [u8; 4] = *b"\0job";

/// What a lead binds to one ticket. Nothing here gives a power, or a longer time than the ticket gives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobOptions {
    /// The kind of job. `gpu.window.kinds` says which kinds wait for the daily hours.
    pub kind: Name,
    #[serde(default)]
    pub start: Start,
    /// How long the lead thinks it runs. It decides only whether the job can wait for the hours and still end in
    /// time: a job that runs longer is not stopped for it. `None` takes `gpu.window.estimate_ms`.
    #[serde(default)]
    pub estimate_ms: Option<NonZeroU64>,
    /// The moment the job is over, finished or not. One past the ticket's deadline gives no more time.
    #[serde(default)]
    pub end: Option<Moment>,
    /// The storage the job needs on its machine.
    #[serde(default)]
    pub storage: Option<Storage>,
    /// The machines it never runs on.
    #[serde(default)]
    pub exclude: Vec<Id>,
    /// How long it waits for a machine. The shorter of this and the ticket's own wait holds.
    #[serde(default = "as_the_ticket_waits")]
    pub wait: Wait,
    /// The most it runs. The shorter of this and the ticket's own cutoff holds.
    #[serde(default)]
    pub timeout_ms: Option<NonZeroU64>,
    /// The lead's first note: a text for its reader. Nothing is decided by it.
    #[serde(default)]
    pub note: String,
}

fn as_the_ticket_waits() -> Wait {
    Wait::Open
}

impl JobOptions {
    /// A job of this kind that says nothing more: its ticket and the Settings decide the rest.
    pub fn of_kind(kind: Name) -> Self {
        Self {
            kind,
            start: Start::default(),
            estimate_ms: None,
            end: None,
            storage: None,
            exclude: Vec::new(),
            wait: as_the_ticket_waits(),
            timeout_ms: None,
            note: String::new(),
        }
    }

    /// The shorter of the wait and the cutoff that a ticket gives and of these.
    fn narrow(&self, wait: &mut Wait, cutoff_ms: &mut Option<u64>) {
        *wait = shorter(wait, &self.wait);
        let timeout = self.timeout_ms.map(NonZeroU64::get);
        *cutoff_ms = cutoff_ms.iter().copied().chain(timeout).min();
    }
}

/// Whether a job waits for the daily hours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Start {
    /// As `gpu.window.kinds` says of its kind.
    #[default]
    ByKind,
    /// At once, whatever the Setting says.
    Now,
    /// In the hours, whatever the Setting says.
    Window,
}

/// One storage place of a machine, as the machine's snapshot shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Storage {
    Mount(Id),
    Role(Name),
}

/// The input of `gpu.order.authorize`: a ticket alone, whose bytes are what they always were, or a ticket and the
/// options bound with it. Both are one act, so no carrier can redeem the ticket before its options stand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Authorisation {
    Ticket(Box<JobTicket>),
    Job {
        ticket: Box<JobTicket>,
        options: Box<JobOptions>,
    },
}

impl Authorisation {
    pub(crate) fn decode(bytes: &[u8]) -> Option<Self> {
        let (ticket, rest) = postcard::take_from_bytes(bytes).ok()?;
        if rest.is_empty() {
            return Some(Self::Ticket(ticket));
        }
        let (options, []) = postcard::take_from_bytes(rest.strip_prefix(&TAG)?).ok()? else {
            return None;
        };
        Some(Self::Job { ticket, options })
    }

    pub(crate) fn into_parts(self) -> (JobTicket, Option<JobOptions>) {
        match self {
            Self::Ticket(ticket) => (*ticket, None),
            Self::Job { ticket, options } => (*ticket, Some(*options)),
        }
    }
}

/// The door's shape: the fields of a ticket, flat as they always were, and `options` beside them. They are spelled out
/// so that the door can describe and check every one.
#[derive(Serialize, Deserialize)]
struct AtDoor {
    ticket: Id,
    target: ReturnPath,
    assignment: DispatchSeen,
    need: String,
    prompt: String,
    difficulty: Difficulty,
    deliverable: String,
    budget: u64,
    unit: String,
    deadline: Moment,
    entry: String,
    inputs: Vec<(String, [u8; 32])>,
    model: String,
    revision: String,
    rule: String,
    verdict_file: String,
    recipient: Id,
    order: PlaceArgs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    options: Option<JobOptions>,
}

impl From<Authorisation> for AtDoor {
    fn from(asked: Authorisation) -> Self {
        let (ticket, options) = asked.into_parts();
        // Every field by name: one added to the ticket does not build until the door shows it.
        let JobTicket {
            ticket,
            target,
            assignment,
            need,
            prompt,
            difficulty,
            deliverable,
            budget,
            unit,
            deadline,
            entry,
            inputs,
            model,
            revision,
            rule,
            verdict_file,
            recipient,
            order,
        } = ticket;
        Self {
            ticket,
            target,
            assignment,
            need,
            prompt,
            difficulty,
            deliverable,
            budget,
            unit,
            deadline,
            entry,
            inputs,
            model,
            revision,
            rule,
            verdict_file,
            recipient,
            order,
            options,
        }
    }
}

impl From<AtDoor> for Authorisation {
    fn from(asked: AtDoor) -> Self {
        let ticket = Box::new(JobTicket {
            ticket: asked.ticket,
            target: asked.target,
            assignment: asked.assignment,
            need: asked.need,
            prompt: asked.prompt,
            difficulty: asked.difficulty,
            deliverable: asked.deliverable,
            budget: asked.budget,
            unit: asked.unit,
            deadline: asked.deadline,
            entry: asked.entry,
            inputs: asked.inputs,
            model: asked.model,
            revision: asked.revision,
            rule: asked.rule,
            verdict_file: asked.verdict_file,
            recipient: asked.recipient,
            order: asked.order,
        });
        match asked.options.map(Box::new) {
            None => Self::Ticket(ticket),
            Some(options) => Self::Job { ticket, options },
        }
    }
}

impl Serialize for Authorisation {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            _ if s.is_human_readable() => AtDoor::from(self.clone()).serialize(s),
            Self::Ticket(ticket) => ticket.serialize(s),
            Self::Job { ticket, options } => (ticket, TAG, options).serialize(s),
        }
    }
}

// A whole frame, not a field of another one: read its bytes to the end, then decode them as the Gate's body does.
struct Frame;
impl<'de> Visitor<'de> for Frame {
    type Value = Authorisation;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a job ticket, alone or with its options")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut input: A) -> Result<Self::Value, A::Error> {
        let mut bytes = Vec::new();
        while let Ok(Some(byte)) = input.next_element::<u8>() {
            bytes.push(byte);
        }
        Authorisation::decode(&bytes).ok_or_else(|| de::Error::custom("invalid authorize frame"))
    }
}

impl<'de> Deserialize<'de> for Authorisation {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if d.is_human_readable() {
            AtDoor::deserialize(d).map(Self::from)
        } else {
            d.deserialize_tuple(usize::MAX, Frame)
        }
    }
}

/// The options row.
#[derive(Serialize, Deserialize)]
struct Bound {
    /// The digest of the whole ticket: of its request, its carrier and its pinned workload with all the rest.
    ticket: [u8; 32],
    options: JobOptions,
}

/// The rows of [`FACTS`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowFact {
    /// The start was put off, at this moment, to the opening of the hours that came next.
    Deferred { at: Moment, until: Moment },
    /// The wait for the hours ended at this moment. It says nothing of a machine.
    Opened { at: Moment },
}

fn options_key(order: Id) -> RowKey {
    part(OPTIONS, order, &[])
}

fn digest(ticket: &JobTicket) -> [u8; 32] {
    file_hash(&encode(ticket))
}

/// The daily hours, in milliseconds of the day in Japan. They may run past midnight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hours {
    opens: u64,
    closes: u64,
}

impl Hours {
    const DEFAULT: Hours = Hours {
        opens: 11 * 60 * MINUTE,
        closes: 13 * 60 * MINUTE,
    };

    /// Hours that do not read, or that open and close at once, are the default's.
    fn of(value: Option<&Value>) -> Hours {
        let read = |entry| value?.as_map()?.get(entry)?.as_text().and_then(time_of_day);
        match (read("opens"), read("closes")) {
            (Some(opens), Some(closes)) if opens != closes => Hours { opens, closes },
            _ => Hours::DEFAULT,
        }
    }

    /// The next opening after `now`; `None` while the hours are open. They are open at their first moment, and
    /// closed at their last.
    fn closed_until(self, now: Moment) -> Option<Moment> {
        let of_day = (now.0 % DAY + JAPAN) % DAY;
        let open = if self.opens < self.closes {
            (self.opens..self.closes).contains(&of_day)
        } else {
            of_day >= self.opens || of_day < self.closes
        };
        let wait = (self.opens + DAY - of_day) % DAY;
        (!open).then_some(Moment(now.0.saturating_add(wait)))
    }
}

/// `HH:MM`, in milliseconds of the day.
fn time_of_day(text: &str) -> Option<u64> {
    let two = |digits: &str, below: u64| {
        let read = digits.len() == 2 && digits.bytes().all(|b| b.is_ascii_digit());
        digits.parse::<u64>().ok().filter(|n| read && *n < below)
    };
    let (hour, minute) = text.split_once(':')?;
    Some((two(hour, 24)? * 60 + two(minute, 60)?) * MINUTE)
}

fn hours_default() -> Value {
    let times = [("opens", "11:00"), ("closes", "13:00")];
    let value = |(entry, at): (&str, &str)| (entry.to_string(), Value::Text(at.to_string()));
    Value::Map(BTreeMap::from(times.map(value)))
}

/// Two kinds that go with their order's erase, and three Settings of the vault. It has no verb and no form of its own:
/// the options come in the ticket's frame, at `gpu.order.authorize`.
pub(super) fn declare(d: &mut Declaration) {
    let beside_an_order = [OPTIONS, FACTS];
    d.kinds
        .iter_mut()
        .find(|kind| kind.name == kinds::ORDER)
        .expect("order kind")
        .erased_with
        .extend(beside_an_order.clone());
    d.kinds
        .extend(beside_an_order.map(|name| KindDecl::new(name.clone(), name, Shape::Table)));
    let key =
        |name, value: Value| KeyDecl::new(name, value.clone(), value, CompareRule::NotComparable);
    d.keys.extend([
        key(DEFERRED_KINDS, Value::List(Vec::new())),
        key(HOURS, hours_default()),
        key(ESTIMATE_MS, Value::Int(ESTIMATE_MS_DEFAULT)),
    ]);
}

/// The Settings of the window, as one act reads them.
struct Policy {
    kinds: Vec<Name>,
    hours: Hours,
    estimate_ms: u64,
}

impl Policy {
    fn of(c: &Call) -> Policy {
        let named = |kind: &Value| {
            let text = kind.as_text().and_then(|text| Name::parse(text).ok());
            kind.as_name().cloned().or(text)
        };
        let listed = c.setting(&DEFERRED_KINDS).and_then(Value::as_list);
        Policy {
            kinds: listed.into_iter().flatten().filter_map(named).collect(),
            hours: Hours::of(c.setting(&HOURS)),
            estimate_ms: c.setting_int(&ESTIMATE_MS, ESTIMATE_MS_DEFAULT),
        }
    }

    /// The opening the job waits for; `None` when it may start now. It may when nothing puts it off, inside the hours,
    /// and when its end comes before a job that starts at the opening and runs its estimate would be done.
    fn waits_until(&self, options: &JobOptions, end: Moment, now: Moment) -> Option<Moment> {
        let put_off = match options.start {
            Start::ByKind => self.kinds.contains(&options.kind),
            Start::Now => false,
            Start::Window => true,
        };
        let opening = self.hours.closed_until(now).filter(|_| put_off)?;
        let estimate = options
            .estimate_ms
            .map_or(self.estimate_ms, NonZeroU64::get);
        (end.0 >= opening.0.saturating_add(estimate)).then_some(opening)
    }
}

/// What stands beside an order whose lead bound options to its ticket.
pub(crate) enum Terms {
    /// The row does not read, or it was bound with another ticket: the order waits, and never starts.
    Unproved,
    /// `end`: the moment the job is over, by its options or its ticket, whichever is sooner.
    Bound {
        options: Box<JobOptions>,
        end: Moment,
    },
}

impl Terms {
    /// `None`: the order has no options, as an ordinary one has none.
    pub(crate) fn of(c: &Call, order: Id) -> Option<Terms> {
        Terms::under(c, order, bound_ticket)
    }

    /// The same at whatever place the order lies, for an act that weighs the jobs of several companies.
    pub(super) fn anywhere(c: &Call, order: Id) -> Option<Terms> {
        Terms::under(c, order, ticket_anywhere)
    }

    fn under(c: &Call, order: Id, its: fn(&Call, Id) -> Option<JobTicket>) -> Option<Terms> {
        let row = c.view.get(&options_key(order))?;
        let (Ok(bound), Some(ticket)) = (row.read_in_form::<Bound>(), its(c, order)) else {
            return Some(Terms::Unproved);
        };
        if bound.ticket != digest(&ticket) {
            return Some(Terms::Unproved);
        }
        let end = bound.options.end.unwrap_or(ticket.deadline);
        Some(Terms::Bound {
            options: Box::new(bound.options),
            end: end.min(ticket.deadline),
        })
    }

    pub(crate) fn end(&self) -> Option<Moment> {
        match self {
            Terms::Unproved => None,
            Terms::Bound { end, .. } => Some(*end),
        }
    }

    /// Why nothing of the order starts any more: its end came, or its workload was withdrawn.
    pub(crate) fn over(&self, c: &Call, order: &OrderRow) -> Option<Name> {
        if self.end()? <= c.cx.at {
            return Some(words::END_PASSED);
        }
        let pinned: Option<WorkloadRow> = c.row(&RowKey::by_id(kinds::WORKLOAD, order.workload));
        pinned
            .is_some_and(|row| row.withdrawn)
            .then_some(words::WORKLOAD_WITHDRAWN)
    }

    /// Why the order starts on no machine now, with the moment that ends.
    pub(crate) fn closed(&self, c: &Call) -> Option<Blocker> {
        let Terms::Bound { options, end } = self else {
            return Some(blocker::because(words::INVALID_BINDING, None));
        };
        let opening = Policy::of(c).waits_until(options, *end, c.cx.at)?;
        Some(Blocker {
            clears_at: Some(opening),
            ..blocker::because(words::WINDOW_CLOSED, None)
        })
    }

    /// What the options say of a start on `machine` now, for an order that stands at `place`. The shared assessment
    /// asks this at a placement and again before the launch, so an order that was placed in the hours is not started
    /// after them.
    pub(super) fn vetoes(
        &self,
        c: &Call,
        order: &OrderRow,
        place: &Place,
        machine: Id,
    ) -> Vec<Blocker> {
        let about = |word| blocker::because(word, Some(machine));
        if let Some(word) = self.over(c, order) {
            return vec![about(word)];
        }
        if let Some(reason) = self.closed(c) {
            return vec![Blocker {
                machine: Some(machine),
                ..reason
            }];
        }
        let Terms::Bound { options, .. } = self else {
            return Vec::new();
        };
        let excluded = options.exclude.contains(&machine);
        let absent = options
            .storage
            .as_ref()
            .is_some_and(|storage| !shows(c, place, machine, storage));
        [
            (excluded, words::NOT_THIS_MACHINE),
            (absent, words::STORAGE_ABSENT),
        ]
        .into_iter()
        .filter_map(|(vetoed, word)| vetoed.then(|| about(word)))
        .collect()
    }
}

/// The machine's own snapshot shows the storage among the disks of the order's place. A machine that reported none,
/// or whose snapshot does not read, shows nothing.
fn shows(c: &Call, place: &Place, machine: Id, storage: &Storage) -> bool {
    let (Some(head), _) = read_head_unchecked(c, machine) else {
        return false;
    };
    head.places.iter().any(|disk| {
        let named = match storage {
            Storage::Mount(id) => disk.mount.id == *id,
            Storage::Role(role) => disk.mount.role == *role,
        };
        named && serves(disk, place)
    })
}

/// When an attempt that starts now is stopped: after its order's cutoff, and never past the end its lead bound. The
/// estimate is no part of it.
pub(crate) fn cutoff_at(terms: Option<&Terms>, order: &OrderRow, now: Moment) -> Option<Moment> {
    let cutoff = order.cutoff_ms.map(|ms| Moment(now.0.saturating_add(ms)));
    cutoff.into_iter().chain(terms.and_then(Terms::end)).min()
}

/// The options that stand beside the order are the ones this call names, or there are none on either side.
pub(crate) fn same(c: &Call, order: Id, options: Option<&JobOptions>) -> bool {
    match (c.view.get(&options_key(order)), options) {
        (None, None) => true,
        (Some(row), Some(options)) => row
            .read_in_form::<Bound>()
            .is_ok_and(|bound| bound.options == *options),
        _ => false,
    }
}

/// `batch` with the options row of the ticket it authorises. Options the job can not meet any more, or that close it
/// to every machine its ticket allows, are refused.
pub(crate) fn bind(
    c: &Call,
    order: Id,
    ticket: &JobTicket,
    options: JobOptions,
    batch: Batch,
) -> Result<Batch, Refusal> {
    let allowed = &ticket.order.limits.machines;
    if options.end.is_some_and(|end| end <= c.cx.at) {
        return Err(refuse(words::END_PASSED, "the job's end is not after now"));
    }
    if matches!(options.wait, Wait::Until(until) if until <= c.cx.at) {
        return Err(wait_over());
    }
    if !allowed.is_empty() && allowed.iter().all(|m| options.exclude.contains(m)) {
        return Err(refuse(
            words::NOT_THIS_MACHINE,
            "the options exclude every machine the ticket allows",
        ));
    }
    let key = options_key(order);
    let row = Bound {
        ticket: digest(ticket),
        options,
    };
    Ok(batch
        .expect(key.clone(), Expected::Absent)
        .put(c.draft(key, &row)?))
}

fn wait_over() -> Refusal {
    refuse(
        words::WAIT_OVER,
        "the job may not wait for a machine until a moment after now",
    )
}

/// Narrows the order a redemption makes to the options bound with its ticket, and answers why it does not start at
/// once. A job that is over, or whose options are not proved, makes no order.
pub(crate) fn redeem(c: &Call, id: Id, row: &mut OrderRow) -> Result<Option<Blocker>, Refusal> {
    let Some(terms) = Terms::of(c, id) else {
        return Ok(None);
    };
    if let Some(word) = terms.over(c, row) {
        return Err(refuse(word, "the job is over: no order of it is made"));
    }
    let Terms::Bound { options, .. } = &terms else {
        return Err(unproved());
    };
    options.narrow(&mut row.wait, &mut row.cutoff_ms);
    if matches!(row.wait, Wait::Until(until) if until <= c.cx.at) {
        return Err(wait_over());
    }
    Ok(terms.closed(c))
}

/// What a ticket leaves a job that is booked on a card of the pool, where no machine of the vault has it.
pub(super) struct Left {
    pub wait: Wait,
    pub cutoff_ms: Option<u64>,
    /// How long its lead thinks it runs, when they said.
    pub estimate_ms: Option<NonZeroU64>,
    /// The moment it is over.
    pub end: Moment,
    /// It needs storage that only a machine of the vault shows.
    pub needs_storage: bool,
}

/// The ticket, narrowed to the options its lead bound with it. The order may not be placed yet.
pub(super) fn left(c: &Call, order: Id, ticket: &JobTicket) -> Result<Left, Refusal> {
    let mut left = Left {
        wait: ticket.order.wait.clone(),
        cutoff_ms: ticket.order.cutoff_ms,
        estimate_ms: None,
        end: ticket.deadline,
        needs_storage: false,
    };
    match Terms::of(c, order) {
        None => {}
        Some(Terms::Unproved) => return Err(unproved()),
        Some(Terms::Bound { options, end }) => {
            options.narrow(&mut left.wait, &mut left.cutoff_ms);
            left.estimate_ms = options.estimate_ms;
            left.end = end;
            left.needs_storage = options.storage.is_some();
        }
    }
    Ok(left)
}

fn unproved() -> Refusal {
    refuse(
        words::INVALID_BINDING,
        "the job's options are not the ones bound with its ticket",
    )
}

fn shorter(one: &Wait, other: &Wait) -> Wait {
    match (one, other) {
        (Wait::No, _) | (_, Wait::No) => Wait::No,
        (Wait::Until(a), Wait::Until(b)) => Wait::Until(*a.min(b)),
        (Wait::Open, wait) | (wait, Wait::Open) => wait.clone(),
    }
}

/// `batch` with the fact this look at an order adds: that its start is put off, or that a wait for the hours which
/// was recorded has ended. Each is written once in the order's life.
pub(crate) fn record(
    c: &Call,
    batch: Batch,
    order: Id,
    closed: Option<&Blocker>,
) -> Result<Batch, Refusal> {
    let deferred = part(FACTS, order, b"defer");
    let at = c.cx.at;
    let (key, fact) = match closed.map(|reason| (&reason.word, reason.clears_at)) {
        Some((word, Some(until))) if *word == words::WINDOW_CLOSED => {
            (deferred, WindowFact::Deferred { at, until })
        }
        None if c.view.get(&deferred).is_some() => {
            (part(FACTS, order, b"open"), WindowFact::Opened { at })
        }
        _ => return Ok(batch),
    };
    if c.view.get(&key).is_some() {
        return Ok(batch);
    }
    let draft = c.draft_beside(&RowKey::by_id(kinds::ORDER, order), key.clone(), &fact)?;
    Ok(batch.expect(key, Expected::Absent).put(draft))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::fixtures;
    use crate::forms::Request;
    use proptest::prelude::*;

    const BATCH: Name = Name::new("batch");

    /// By Japan's clock, on the day after the epoch's.
    fn japan(hour: u64, minute: u64) -> Moment {
        Moment(DAY + (hour * 60 + minute) * MINUTE - JAPAN)
    }

    fn hours(opens: &str, closes: &str) -> Hours {
        let times = [("opens", opens), ("closes", closes)];
        let value = times.map(|(entry, at)| (entry.to_string(), Value::Text(at.to_string())));
        Hours::of(Some(&Value::Map(value.into())))
    }

    #[test]
    fn the_hours_are_open_at_their_first_moment_and_closed_at_their_last() {
        let (opening, tomorrow) = (japan(11, 0), Moment(japan(11, 0).0 + DAY));
        for (now, closed_until) in [
            (japan(0, 0), Some(opening)),
            (Moment(opening.0 - 1), Some(opening)),
            (opening, None),
            (Moment(japan(13, 0).0 - 1), None),
            (japan(13, 0), Some(tomorrow)),
            (japan(23, 59), Some(tomorrow)),
        ] {
            assert_eq!(Hours::DEFAULT.closed_until(now), closed_until, "{now:?}");
        }
    }

    #[test]
    fn hours_that_do_not_read_are_the_defaults() {
        assert_eq!(Hours::of(Some(&hours_default())), Hours::DEFAULT);
        let night = hours("22:30", "06:00");
        assert_eq!(night.closed_until(japan(23, 0)), None);
        assert_eq!(night.closed_until(japan(5, 59)), None);
        assert_eq!(night.closed_until(japan(6, 0)), Some(japan(22, 30)));
        for wrong in ["", "11", "9:00", "24:00", "11:60", "+1:00", "11:00:00"] {
            assert_eq!(hours(wrong, "13:00"), Hours::DEFAULT, "{wrong}");
            assert_eq!(hours("11:00", wrong), Hours::DEFAULT, "{wrong}");
        }
        assert_eq!(hours("12:00", "12:00"), Hours::DEFAULT);
        for value in [
            None,
            Some(Value::Bool(true)),
            Some(Value::Map(BTreeMap::new())),
        ] {
            assert_eq!(Hours::of(value.as_ref()), Hours::DEFAULT);
        }
    }

    #[test]
    fn the_shorter_wait_holds() {
        let until = |at| Wait::Until(Moment(at));
        for (one, other, holds) in [
            (Wait::No, Wait::Open, Wait::No),
            (Wait::No, until(5), Wait::No),
            (until(5), until(7), until(5)),
            (until(5), Wait::Open, until(5)),
            (Wait::Open, Wait::Open, Wait::Open),
        ] {
            assert_eq!(shorter(&one, &other), holds);
            assert_eq!(shorter(&other, &one), holds);
        }
    }

    proptest! {
        /// The next opening is the first open moment after a closed one, less than a day on.
        #[test]
        fn the_next_opening_is_the_first_open_moment(
            opens in 0..1_440u64,
            length in 1..1_440u64,
            now in 0..400 * DAY,
            between in 0..DAY,
        ) {
            let closes = (opens + length) % 1_440 * MINUTE;
            let hours = Hours { opens: opens * MINUTE, closes };
            if let Some(next) = hours.closed_until(Moment(now)) {
                let wait = next.0 - now;
                prop_assert!(0 < wait && wait < DAY);
                prop_assert_eq!(hours.closed_until(next), None);
                let still = Moment(now + between % wait);
                prop_assert_eq!(hours.closed_until(still), Some(next));
            }
        }

        /// A job waits exactly when it is put off, the hours are closed, and it would still end in time by its
        /// estimate if it started at the opening. The one moment of the edge is still in time.
        #[test]
        fn a_job_waits_only_for_an_opening_that_leaves_room_for_its_estimate(
            start in prop::sample::select(vec![Start::ByKind, Start::Now, Start::Window]),
            listed: bool,
            now in 1..3 * DAY,
            estimate in prop::option::of(1..2 * DAY),
            fallback in 0..2 * DAY,
            spare in prop::option::of(0..DAY),
        ) {
            let kinds = Vec::from_iter(listed.then_some(BATCH));
            let policy = Policy { kinds, hours: Hours::DEFAULT, estimate_ms: fallback };
            let estimate_ms = estimate.and_then(NonZeroU64::new);
            let options = JobOptions { start, estimate_ms, ..JobOptions::of_kind(BATCH) };
            let opening = Hours::DEFAULT.closed_until(Moment(now));
            // When a job that starts at the opening would be done, and an end that leaves `spare` after it. `None`: one
            // millisecond too soon.
            let done = opening.map_or(now, |at| at.0) + estimate.unwrap_or(fallback);
            let end = Moment(spare.map_or(done - 1, |ms| done + ms));
            let put_off = start == Start::Window || (start == Start::ByKind && listed);
            let waits = policy.waits_until(&options, end, Moment(now));
            prop_assert_eq!(waits, opening.filter(|_| put_off && spare.is_some()));
        }

        /// The end only ever takes time away, and an order without options keeps its own cutoff.
        #[test]
        fn an_end_never_gives_time(
            cutoff in prop::option::of(0..DAY),
            end in 0..6 * DAY,
            now in 0..3 * DAY,
        ) {
            let options = Box::new(JobOptions::of_kind(BATCH));
            let terms = Terms::Bound { options, end: Moment(end) };
            let order = OrderRow { cutoff_ms: cutoff, ..fixtures::order(Request::default()) };
            let own = cutoff.map(|ms| Moment(now + ms));
            prop_assert_eq!(cutoff_at(None, &order, Moment(now)), own);
            let bound = cutoff_at(Some(&terms), &order, Moment(now));
            prop_assert_eq!(bound, Some(own.map_or(Moment(end), |own| own.min(Moment(end)))));
        }
    }
}
