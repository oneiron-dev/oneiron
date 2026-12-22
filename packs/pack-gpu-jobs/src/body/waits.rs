//! The wait history. Two observations folded into the home placing pass, over what its own batch leaves: an
//! order's spell, one uninterrupted wait for its admission and its first proved start; and the issuer queue's
//! spell, one backlog with no real start anywhere in it. Each crosses once, when it has run `gpu.wait.after_ms` as
//! that Setting stands at the pass, and the crossing is written once, under an id of its purpose, the vault, its
//! order (or the queue) and the spell's generation, in the same batch as the pass and expecting every row it was
//! read from. The serving pass keeps the evidence of each start beside its attempt. Neither observation posts: a
//! notice owed to a bound order's return destination is a row that another part delivers.

use super::{Call, answer, encode, numbered, part, parted};
use crate::forms::waits::{
    AFTER_MS, AFTER_MS_DEFAULT, CHANGE, CURSOR, HISTORY, NOTICE, ORDER_SPELL, QUEUE_SPELL,
};
use crate::forms::{
    AttemptPhase, AttemptRow, Blocker, CancelRow, JobTicket, OpenRow, OrderRow, OrderState,
    OrderStateRow, OrderWaitCursor, PlacementRow, QueueCrossing, QueueWaitCursor, WaitEvent,
    WaitHistory, WaitMark, WaitMember, WaitNotice, WaitStart,
};
use crate::{blocker, kinds, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::form;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, Want};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The key of the queue's cursor, and the head of the keys of its crossings: no order's id starts it, so no
/// order's erase takes it.
const QUEUE: &[u8] = b"queue";
/// What follows an order's id and `/` in the key of a row of its history: its own crossing, its place at a
/// crossing of the queue, a proved start, a notice it anchors.
const OWN: u8 = b'c';
const IN_QUEUE: u8 = b'q';
const START: u8 = b's';
const NOTICE_OF: u8 = b'n';
// The scheduled job reads the issuer queue across all places. A direct call may
// only read and update its own slice. Keep each slice where its orders are.
fn queue_cursor_key(place: Place) -> RowKey {
    RowKey::new(CURSOR, [QUEUE, &encode(&place)].concat())
}

fn queue_crossing_key(id: Id) -> RowKey {
    RowKey::new(HISTORY, [QUEUE, &id.to_stored()].concat())
}

fn queue_member_prefix(incident: Id) -> Vec<u8> {
    [QUEUE, &incident.to_stored(), b"/"].concat()
}

fn queue_member_key(incident: Id, order: Id) -> RowKey {
    RowKey::new(
        HISTORY,
        [queue_member_prefix(incident), order.to_stored().to_vec()].concat(),
    )
}

fn cursor_key(order: Id) -> RowKey {
    part(CURSOR, order, &[])
}

fn history_key(order: Id, of: u8, rest: &[u8]) -> RowKey {
    part(HISTORY, order, &[[of].as_slice(), rest].concat())
}

fn mark_key(order: Id, of: u8, generation: u32) -> RowKey {
    history_key(order, of, &generation.to_be_bytes())
}

fn start_key(order: Id, n: u16) -> RowKey {
    history_key(order, START, &n.to_be_bytes())
}

fn order_key(order: Id) -> RowKey {
    RowKey::by_id(kinds::ORDER, order)
}

/// A row expected exactly as this act read it: its version, or no row.
fn as_read(call: &Call, key: &RowKey) -> Expected {
    call.view
        .get(key)
        .map_or(Expected::Absent, |row| Expected::Version(row.version()))
}

/// The rows as the pass's own batch leaves them: what it puts reads as put, what it deletes as gone, and any other
/// row as this act read it.
struct After<'a> {
    call: &'a Call<'a>,
    wants: BTreeMap<RowKey, Option<&'a Draft>>,
}

impl<'a> After<'a> {
    fn of(call: &'a Call<'a>, batch: &'a Batch) -> After<'a> {
        let mut wants = BTreeMap::new();
        for want in &batch.wants {
            match want {
                Want::Put(draft) => wants.insert(draft.key.clone(), Some(draft)),
                Want::Delete(key) => wants.insert(key.clone(), None),
                Want::Owe { .. } => None,
            };
        }
        After { call, wants }
    }

    fn row<T: Serialize + DeserializeOwned>(&self, key: &RowKey) -> Option<T> {
        match self.wants.get(key) {
            Some(Some(draft)) => form::decode(&draft.body).ok(),
            Some(None) => None,
            None => self.call.row(key),
        }
    }

    /// What the batch does under the rows of an order in one table.
    fn under(
        &self,
        table: &Name,
        order: Id,
    ) -> impl Iterator<Item = (&RowKey, &Option<&'a Draft>)> {
        let prefix = part(table.clone(), order, &[]);
        let within =
            move |key: &RowKey| key.table == prefix.table && key.key.starts_with(&prefix.key);
        let from = part(table.clone(), order, &[]);
        self.wants
            .range(from..)
            .take_while(move |(key, _)| within(key))
    }

    /// Only bootstrap old orders from their placements once. Afterwards the
    /// cursor and this pass's assignments identify every relevant attempt.
    fn assignments(&self, id: Id, before: Option<&OrderWaitCursor>) -> BTreeMap<u16, PlacementRow> {
        let mut rows = match before {
            None => self.call.placements(id).into_iter().collect(),
            Some(cursor) => {
                let n = cursor.assigned;
                let last = self.call.row(&numbered(kinds::PLACEMENT, id, n));
                last.map(|row| (n, row))
                    .into_iter()
                    .collect::<BTreeMap<_, _>>()
            }
        };
        for (key, draft) in self.under(&kinds::PLACEMENT, id) {
            if let Some(n) = number(&key.key)
                && let Some(row) = draft.and_then(|d| form::decode(&d.body).ok())
            {
                rows.insert(n, row);
            }
        }
        rows
    }
}

fn number(key: &[u8]) -> Option<u16> {
    Some(u16::from_be_bytes(parted(key)?.1.try_into().ok()?))
}

fn matched(order: Id, n: u16, placement: &PlacementRow, attempt: &AttemptRow) -> bool {
    attempt.try_number == u32::from(n)
        && attempt.key == super::placing::attempt_key(order, n)
        && placement.key == attempt.key
        && placement.machine == attempt.machine
}

/// A stop request is not a running observation. Nor is the time written on
/// an ask, including a launch the service refused before execution.
fn ran(attempt: &AttemptRow) -> bool {
    match attempt.phase {
        AttemptPhase::Running => true,
        AttemptPhase::Ended => attempt.end.as_ref().is_some_and(|end| {
            ![
                words::NEVER_STARTED,
                words::START_WINDOW_PASSED,
                words::WRITTEN_OFF,
            ]
            .contains(&end.cause)
                && (end.exit.is_some() || end.occupied_ms > 0 || end.checkpoint.is_some())
        }),
        _ => false,
    }
}

/// Keep only transitions not yet consumed by a placing pass. A cancel can
/// remove OPEN before the first pass; it can still bridge two other waits.
fn pending(call: &Call, batch: Batch, order: Id, suffix: &[u8]) -> Result<Batch, Refusal> {
    let key = part(CHANGE, order, suffix);
    let draft = call.draft_beside(&order_key(order), key, &order)?;
    Ok(call.put_as_read(batch, draft))
}

pub(super) fn order_answer(call: &Call, name: &Name) -> Result<Answer, Refusal> {
    let mut answer = super::orders::order_verb(call, name)?;
    if name == &verbs::ORDER_CANCEL && answer.waits_on.is_none() {
        let cancelled = answer.batch.wants.iter().find_map(|want| match want {
            Want::Put(d) if d.key.table == kinds::CANCEL => Some(parted(&d.key.key)?.0),
            _ => None,
        });
        if let Some(id) = cancelled {
            answer.batch = pending(call, answer.batch, id, b"cancel")?;
        }
    }
    Ok(answer)
}

/// Persist evidence in the very batch that reports it. A later lookup may
/// change Running to Unconfirmed, or overwrite the row with an end.
pub(super) fn served(call: &Call, mut answer: Answer) -> Result<Answer, Refusal> {
    if answer.waits_on.is_some() {
        return Ok(answer);
    }
    let proved = answer
        .batch
        .wants
        .iter()
        .filter_map(|want| {
            let Want::Put(draft) = want else { return None };
            if draft.key.table != kinds::ATTEMPT {
                return None;
            }
            let (order, _) = parted(&draft.key.key)?;
            let n = number(&draft.key.key)?;
            let attempt = form::decode::<AttemptRow>(&draft.body).ok()?;
            let slot = numbered(kinds::PLACEMENT, order, n);
            let placement = call.row::<PlacementRow>(&slot)?;
            if !matched(order, n, &placement, &attempt) || !ran(&attempt) {
                return None;
            }
            let start = WaitStart {
                key: attempt.key,
                machine: attempt.machine,
                at: call.cx.at,
            };
            Some((order, n, slot, start))
        })
        .collect::<Vec<_>>();
    for (order, n, slot, start) in proved {
        let key = start_key(order, n);
        if call.view.get(&key).is_some() {
            continue;
        }
        let guarded = answer.batch.expect(slot.clone(), as_read(call, &slot));
        let batch = once(call, guarded, Some(order), key, &start)?;
        answer.batch = pending(call, batch, order, &n.to_be_bytes())?;
    }
    Ok(answer)
}

/// Where an order stands as the pass leaves it.
enum Stand {
    /// Not shown, or erased: nothing is written for it.
    Gone,
    /// Closed, or cancelled (a cancel wins though the order is still open), at this moment.
    Over(Moment),
    /// The start of its current attempt is proved, and the attempt has no end.
    Running,
    /// It waits: open with its reasons, or placed with no start proved.
    Waits(Waiting),
}

struct Waiting {
    /// Its reasons, as the reader is shown them.
    blocked: Vec<Blocker>,
    /// Placed, and no start of the attempt is proved.
    in_flight: bool,
    /// Placed by this pass.
    placed_now: bool,
}

impl Waiting {
    /// Not deferred on purpose: an order that waits for another order's end is not due yet.
    fn due(&self) -> bool {
        !self
            .blocked
            .iter()
            .any(|reason| reason.word == words::AFTER_ORDER)
    }

    /// The placer checks these gates before it can admit work. A machine
    /// assignment by itself (including a change of offer) proves no such progress.
    fn held(&self) -> bool {
        !self.in_flight
            && self
                .blocked
                .iter()
                .any(|reason| reason.word == words::AFTER_ORDER || reason.word == words::CAP_FULL)
    }
}

/// One order as one pass sees it.
struct Seen {
    id: Id,
    stand: Stand,
    opened: Moment,
    /// Its proved starts, by attempt, with their moment.
    starts: BTreeMap<u16, Moment>,
    /// Its cursor as this act read it.
    cursor: Option<OrderWaitCursor>,
    /// The attempts whose rows its stand was read from: the last placed, as read and as the batch leaves it.
    attempts: BTreeSet<u16>,
}

/// The reasons as a reader is shown them: those of the machines the order may run on (any, when its limits name
/// none) and those of no machine, by machine (none first), word, key and moment, each once. A machine it is
/// limited to and that offers nothing stays in, with its own word.
fn shown(order: &OrderRow, blocked: &[Blocker]) -> Vec<Blocker> {
    let limits = &order.limits.machines;
    let allowed = |reason: &&Blocker| {
        reason
            .machine
            .is_none_or(|m| limits.is_empty() || limits.contains(&m))
    };
    let mut shown: Vec<Blocker> = blocked.iter().filter(allowed).cloned().collect();
    shown.sort_by(|a, b| {
        (a.machine, &a.word, &a.key, a.clears_at).cmp(&(b.machine, &b.word, &b.key, b.clears_at))
    });
    shown.dedup();
    shown
}

/// Read the durable proof even if this pass closes the order. On upgrade
/// also accept a matching legacy service row (before the pass overwrites it).
fn starts(call: &Call, id: Id, placements: &BTreeMap<u16, PlacementRow>) -> BTreeMap<u16, Moment> {
    let mut proved = BTreeMap::new();
    for (&n, placement) in placements {
        let key = numbered(kinds::ATTEMPT, id, n);
        let Some(attempt) = call.row::<AttemptRow>(&key) else {
            continue;
        };
        if !matched(id, n, placement, &attempt) {
            continue;
        }
        let proof = call.row::<WaitStart>(&start_key(id, n));
        if let Some(start) =
            proof.filter(|s| s.key == placement.key && s.machine == placement.machine)
        {
            proved.insert(n, start.at);
        } else if ran(&attempt) {
            proved.insert(n, attempt.started_at);
        }
    }
    proved
}

fn observe(call: &Call, after: &After, id: Id, now: Moment) -> Seen {
    let cursor = call.row::<OrderWaitCursor>(&cursor_key(id));
    let placements = after.assignments(id, cursor.as_ref());
    let attempts = placements.keys().copied().collect();
    let starts = starts(call, id, &placements);
    let order: Option<OrderRow> = after.row(&order_key(id));
    let state: Option<OrderStateRow> = after.row(&part(kinds::ORDER_STATE, id, &[]));
    let open: Option<OpenRow> = after.row(&part(kinds::OPEN, id, &[]));
    let cancel: Option<CancelRow> = after.row(&part(kinds::CANCEL, id, &[]));
    let opened = open
        .as_ref()
        .map(|open| open.since)
        .or(order.as_ref().map(|order| order.placed_at))
        .unwrap_or(now);
    let stand = match (order, state) {
        (Some(order), Some(state)) => match cancel {
            Some(cancel) => Stand::Over(cancel.at.min(now)),
            None if open.is_none() => Stand::Over(now),
            None => stand(after, id, &order, &state, &placements, &starts, now),
        },
        _ => Stand::Gone,
    };
    Seen {
        id,
        stand,
        opened: opened.min(now),
        starts,
        cursor,
        attempts,
    }
}

fn stand(
    after: &After,
    id: Id,
    order: &OrderRow,
    state: &OrderStateRow,
    placements: &BTreeMap<u16, PlacementRow>,
    starts: &BTreeMap<u16, Moment>,
    now: Moment,
) -> Stand {
    let reasons = match &state.state {
        OrderState::Open { blocked, .. } => blocked.clone(),
        OrderState::Placed { .. } => Vec::new(),
        OrderState::Done | OrderState::GivenUp { .. } | OrderState::Cancelled => {
            return Stand::Over(now);
        }
    };
    let placed_now = after
        .under(&kinds::PLACEMENT, id)
        .any(|(_, draft)| draft.is_some());
    if let Some((n, placement)) = placements.last_key_value() {
        let attempt: Option<AttemptRow> = after.row(&numbered(kinds::ATTEMPT, id, *n));
        if attempt.as_ref().is_none_or(|attempt| attempt.end.is_none()) {
            if starts.contains_key(n) {
                return Stand::Running;
            }
            // No start is proved: the attempt is open, or its end is not known, on the machine it was placed on.
            let unknown = attempt
                .as_ref()
                .is_some_and(|attempt| attempt.phase == AttemptPhase::Unconfirmed);
            let word = if unknown {
                words::ATTEMPT_UNCONFIRMED
            } else {
                words::ATTEMPT_OPEN
            };
            let blocked = match reasons.is_empty() {
                true => vec![blocker::because(word, Some(placement.machine))],
                false => reasons,
            };
            return Stand::Waits(Waiting {
                blocked: shown(order, &blocked),
                in_flight: true,
                placed_now,
            });
        }
    }
    Stand::Waits(Waiting {
        blocked: shown(order, &reasons),
        in_flight: false,
        placed_now,
    })
}

/// One pass of an order's own spell. A proved start ends it for good: no spell of the order begins after one.
/// The first spell begins at the order's opening, however late it is first seen; a live admission after a reason
/// that cleared by progress closes the spell, and the watch for the first start begins at it; a wait it falls back
/// into before any start begins at that pass. An assignment, a look-up, a requeue or a changed reason alone begin
/// nothing.
fn order_spell(cursor: &mut OrderWaitCursor, stand: &Stand, opened: Moment, now: Moment) {
    let waiting = match stand {
        Stand::Waits(waiting) if !cursor.started => waiting,
        _ => {
            cursor.since = None;
            cursor.held = false;
            cursor.cleared = false;
            return;
        }
    };
    let begin = |cursor: &mut OrderWaitCursor, since: Moment, cleared: bool| {
        cursor.generation = cursor.generation.saturating_add(1);
        cursor.since = Some(since);
        cursor.crossed = false;
        cursor.cleared = cleared;
    };
    if cursor.since.is_none() {
        let since = if cursor.generation == 0 { opened } else { now };
        begin(cursor, since, false);
    } else if waiting.in_flight && waiting.placed_now && cursor.held {
        begin(cursor, now, true);
    } else if !waiting.in_flight && cursor.cleared {
        begin(cursor, now, false);
    }
    cursor.held = waiting.held() || (cursor.held && !waiting.in_flight);
}

/// The left end of the backlog that reaches `now`: from the earliest admission of a member, back through every
/// stretch that meets it (a member that left, the spell before), never over a known empty gap.
fn reached(mut from: Moment, stretches: &[(Moment, Moment)]) -> Moment {
    while let Some(earlier) = stretches
        .iter()
        .filter(|(a, b)| *b >= from && *a < from)
        .map(|(a, _)| *a)
        .min()
    {
        from = earlier;
    }
    from
}

/// The id of an order's crossing: its purpose, the vault, the order and the spell's generation.
fn order_crossing_id(call: &Call, order: Id, generation: u32) -> Id {
    Id::of(
        ORDER_SPELL,
        &[
            &call
                .view
                .get(&order_key(order))
                .expect("observed order")
                .stamp
                .basis
                .to_stored(),
            &order.to_stored(),
            &generation.to_be_bytes(),
        ],
    )
}

/// The id of a crossing of the issuer queue: its purpose, the vault and the spell's generation.
fn queue_crossing_id(queue: &QueueWaitCursor) -> Option<Id> {
    Some(Id::of(
        QUEUE_SPELL,
        &[&queue.issuer?.to_stored(), &queue.generation.to_be_bytes()],
    ))
}

/// An order's binding, as `gpu.order.bound` keeps it: read here for its return destination only.
#[derive(Serialize, Deserialize)]
struct BindingSeen {
    ticket: JobTicket,
    authorised_by: Id,
    placed: bool,
}

/// The return destination of a bound order whose binding is placed: unbound work has none, and is counted only.
fn destination(call: &Call, order: Id) -> Option<Vec<u8>> {
    let bound = call
        .row::<BindingSeen>(&part(kinds::BINDING, order, &[]))
        .filter(|bound| bound.placed)?;
    let target = &bound.ticket.target;
    Some(encode(&(target.place, target.lead, target.room)))
}

/// The rows an order's observation was read from, expected as this act read them: a cancel, a close, an attempt's
/// row, a kept start or a cursor that another act wrote meanwhile makes the whole pass stale, and the next pass
/// folds again.
fn guarded(call: &Call, batch: Batch, seen: &Seen) -> Batch {
    let id = seen.id;
    let rows = [
        order_key(id),
        part(kinds::BINDING, id, &[]),
        part(kinds::OPEN, id, &[]),
        part(kinds::CANCEL, id, &[]),
        part(kinds::ORDER_STATE, id, &[]),
    ];
    let attempts = seen.attempts.iter().flat_map(|n| {
        [
            numbered(kinds::PLACEMENT, id, *n),
            numbered(kinds::ATTEMPT, id, *n),
            start_key(id, *n),
        ]
    });
    let dependency = call
        .row::<OrderRow>(&order_key(id))
        .and_then(|row| row.after);
    rows.into_iter()
        .chain(dependency.map(|other| part(kinds::ORDER_STATE, other, &[])))
        .chain(attempts)
        .chain([cursor_key(id)])
        .fold(batch, |batch, key| {
            let is = as_read(call, &key);
            batch.expect(key, is)
        })
}

/// A row of the history, written once: one already written is not written again.
fn once<T: Serialize>(
    call: &Call,
    batch: Batch,
    beside: Option<Id>,
    key: RowKey,
    row: &T,
) -> Result<Batch, Refusal> {
    if call.view.get(&key).is_some() {
        return Ok(batch);
    }
    let draft = match beside {
        Some(order) => call.draft_beside(&order_key(order), key.clone(), row)?,
        None => call.draft(key.clone(), row)?,
    };
    Ok(batch.expect(key, Expected::Absent).put(draft))
}

/// A row of the history written from one order, written once: Memory lineage ties its life to
/// that order's erase even when its key is indexed by a queue incident first.
fn once_from_order<T: Serialize>(
    call: &Call,
    batch: Batch,
    order: Id,
    key: RowKey,
    row: &T,
) -> Result<Batch, Refusal> {
    if call.view.get(&key).is_some() {
        return Ok(batch);
    }
    let source = order_key(order);
    let draft = call.draft_beside(&source, key, row)?;
    let writer = call.core.memory().writer().unwrap_or(Writer {
        id: call.cx.actor.id,
        class: WriterClass::Outside,
    });
    let cx = WriteContext {
        writer,
        at: call.cx.at,
    };
    let kind = KindDecl::new(HISTORY, HISTORY, Shape::Table);
    let put = call.core.memory().put_table_row_in_batch(
        call.view,
        &kind,
        &cx,
        draft,
        &[source],
        &Batch::new(),
    )?;
    Ok(batch.and(put))
}

fn member(order: Id, mark: &WaitMark) -> WaitMember {
    WaitMember {
        order,
        blocked: mark.blocked.clone(),
        earliest: mark.earliest,
    }
}

/// Both scheduled and direct placing passes observe the orders in their scope.
pub(super) fn placed(call: &Call, answer: Answer) -> Result<Answer, Refusal> {
    if answer.waits_on.is_some() {
        return Ok(answer);
    }
    let mut answer = answer;
    let batch = std::mem::take(&mut answer.batch);
    answer.batch = observed(call, batch)?;
    Ok(answer)
}

/// What one pass folds from what it saw: each order's next cursor, the queue's backlog with each member's
/// admission, the stretches of the members that left it, and the latest start the queue takes as progress.
struct Fold {
    next: BTreeMap<Id, OrderWaitCursor>,
    members: BTreeMap<Id, Moment>,
    left: Vec<(Moment, Moment)>,
    progress: Option<Moment>,
}

impl Fold {
    /// A cancellation can remove even an order that appeared after the
    /// previous pass. Its interval matters for continuity, not membership.
    fn demand(
        &mut self,
        seen: &Seen,
        was: bool,
        started: Option<Moment>,
        now: Moment,
    ) -> Option<Moment> {
        let prior = seen.cursor.as_ref().and_then(|cursor| cursor.queued_since);
        if let Stand::Waits(waiting) = &seen.stand
            && waiting.due()
        {
            let first = if seen.cursor.is_none() {
                seen.opened
            } else {
                now
            };
            let admitted = prior.filter(|_| was && started.is_none()).unwrap_or(first);
            self.members.insert(seen.id, admitted);
            return Some(admitted);
        }
        let until = match &seen.stand {
            Stand::Over(at) if was || seen.cursor.is_none() => *at,
            Stand::Running if was => started.unwrap_or(now),
            Stand::Waits(_) if was => now,
            _ => return None,
        };
        self.left
            .push((prior.unwrap_or(seen.opened), until.min(now)));
        None
    }
}

/// Starts first: each proved start of an attempt is taken once, as the order's first start and as the queue's
/// progress, whether or not its order closed since. Then each order's spell, and its place in the backlog: every
/// due wait and every attempt with no proved start is in it, admitted at its opening when it is first seen.
fn fold(seen: &[Seen], queue: &QueueWaitCursor, now: Moment) -> Fold {
    let was: BTreeSet<Id> = queue.members.iter().copied().collect();
    let mut fold = Fold {
        next: BTreeMap::new(),
        members: BTreeMap::new(),
        left: Vec::new(),
        progress: None,
    };
    for seen in seen {
        let before = seen.cursor.clone().unwrap_or_default();
        let mut cursor = before.clone();
        cursor.assigned = seen.attempts.last().copied().unwrap_or(before.assigned);
        let fresh = seen
            .starts
            .iter()
            .filter(|(n, _)| **n > before.starts_seen)
            .map(|(_, at)| *at);
        let started = fresh.max().map(|at| at.min(now));
        if let Some(last) = seen.starts.keys().last() {
            cursor.starts_seen = cursor.starts_seen.max(*last);
            cursor.started = true;
        }
        let in_spell = |at: &Moment| queue.since.is_none_or(|since| *at >= since);
        fold.progress = fold.progress.max(started.filter(in_spell));
        order_spell(&mut cursor, &seen.stand, seen.opened, now);
        cursor.queued_since = fold.demand(seen, was.contains(&seen.id), started, now);
        fold.next.insert(seen.id, cursor);
    }
    fold
}

/// The queue's spell after a pass: reset only by a proved start in it or an empty backlog; after a start measured
/// anew from it; after a known empty gap, from the refill; never before the first moment the queue can know.
fn queue_spell(fold: &Fold, queue: &QueueWaitCursor, fresh: bool, now: Moment) -> QueueWaitCursor {
    let members = fold.members.keys().copied().collect();
    let mut spell = QueueWaitCursor {
        members,
        at: now,
        ..queue.clone()
    };
    let Some(first) = fold.members.values().min() else {
        spell.since = None;
        spell.crossed = false;
        return spell;
    };
    let before = queue.since.map(|since| (since, queue.at));
    let stretches: Vec<(Moment, Moment)> = fold.left.iter().copied().chain(before).collect();
    // The earliest moment the backlog can begin: its spell's own start, or the pass that last found it empty, or
    // (never observed) any moment its orders' stored times give; after a start, that start.
    let known = match (queue.since, fresh) {
        (Some(since), _) => since,
        (None, true) => Moment(0),
        (None, false) => queue.at,
    };
    let floor = fold.progress.map_or(known, |at| at.max(known));
    let since = reached(*first, &stretches).max(floor).min(now);
    if fold.progress.is_some() || queue.since != Some(since) {
        spell.generation = spell.generation.saturating_add(1);
        spell.since = Some(since);
        spell.crossed = false;
    }
    spell
}

/// The crossings of one pass, as each order's rows are written.
struct Crossing<'a> {
    now: Moment,
    mark: u64,
    /// The queue's crossing of this pass, with its spell and its members.
    queue: Option<(Id, &'a QueueWaitCursor)>,
    members: &'a BTreeMap<Id, Moment>,
}

impl Crossing<'_> {
    fn due(&self, since: Option<Moment>, crossed: bool) -> bool {
        since.is_some_and(|since| !crossed && self.now.0.saturating_sub(since.0) >= self.mark)
    }
}

/// One order's rows after a pass: its crossing when its spell crossed, its place at the queue's crossing when it
/// is a member, and its cursor when it changed, each with the rows its stand was read from expected as read. The
/// id of its crossing, when it crossed.
fn write_order(
    call: &Call,
    mut batch: Batch,
    seen: &Seen,
    mut cursor: OrderWaitCursor,
    crossing: &Crossing,
) -> Result<(Batch, Option<Id>), Refusal> {
    let changed = match &seen.cursor {
        Some(before) => *before != cursor,
        None => cursor != OrderWaitCursor::default() && !matches!(seen.stand, Stand::Over(_)),
    };
    let (mut wrote, mut flagged) = (false, None);
    if let Stand::Waits(waiting) = &seen.stand {
        let (blocked, earliest) = (waiting.blocked.clone(), blocker::earliest(&waiting.blocked));
        if crossing.due(cursor.since, cursor.crossed) {
            cursor.crossed = true;
            let id = order_crossing_id(call, seen.id, cursor.generation);
            let since = cursor.since.unwrap_or(crossing.now);
            let row = WaitMark {
                id,
                generation: cursor.generation,
                since,
                at: crossing.now,
                blocked: blocked.clone(),
                earliest,
            };
            batch = once(
                call,
                batch,
                Some(seen.id),
                mark_key(seen.id, OWN, cursor.generation),
                &row,
            )?;
            (wrote, flagged) = (true, Some(id));
        }
        if let Some((id, spell)) = crossing.queue
            && let Some(since) = spell.since
            && crossing.members.contains_key(&seen.id)
        {
            let row = WaitMark {
                id,
                generation: spell.generation,
                since,
                at: crossing.now,
                blocked,
                earliest,
            };
            batch = once(
                call,
                batch,
                Some(seen.id),
                history_key(seen.id, IN_QUEUE, &id.to_stored()),
                &row,
            )?;
            batch = once_from_order(
                call,
                batch,
                seen.id,
                queue_member_key(id, seen.id),
                &seen.id,
            )?;
            wrote = true;
        }
    }
    if wrote || changed {
        let draft = call.draft_beside(&order_key(seen.id), cursor_key(seen.id), &cursor)?;
        batch = batch.put(draft);
    }
    Ok((batch, flagged))
}

/// A pass by hand must never move a cursor between places. At the home job,
/// fold the visible slices together and put the same spell back beside each
/// nonempty slice. Only the member ids are local; turnover preserves the spell.
#[derive(Default)]
struct Queue {
    slices: BTreeMap<Place, QueueWaitCursor>,
    prior: QueueWaitCursor,
}

impl Queue {
    fn read(call: &Call) -> Self {
        let mut queue = Self::default();
        for (key, row) in call.rows::<QueueWaitCursor>(&CURSOR, QUEUE) {
            let Ok(place) = postcard::from_bytes::<Place>(&key[QUEUE.len()..]) else {
                continue;
            };
            queue.slices.insert(place, row);
        }
        let active = queue.slices.values().filter(|q| q.since.is_some());
        let mut prior = active
            .min_by_key(|q| (q.since, !q.crossed, q.issuer))
            .or_else(|| queue.slices.values().max_by_key(|q| q.generation))
            .cloned()
            .unwrap_or_default();
        prior.members = queue
            .slices
            .values()
            .flat_map(|q| q.members.iter().copied())
            .collect();
        prior.at = queue
            .slices
            .values()
            .map(|q| q.at)
            .max()
            .unwrap_or_default();
        queue.prior = prior;
        queue
    }

    fn write(
        self,
        call: &Call,
        mut batch: Batch,
        spell: &QueueWaitCursor,
    ) -> Result<Batch, Refusal> {
        let mut groups: BTreeMap<Place, Vec<Id>> = BTreeMap::new();
        for id in &spell.members {
            if let Some(row) = call.view.get(&order_key(*id)) {
                groups.entry(row.place).or_default().push(*id);
            }
        }
        for (place, prior) in &self.slices {
            if prior.since.is_some() {
                groups.entry(*place).or_default();
            }
        }
        for (place, members) in groups {
            let mut local = QueueWaitCursor {
                members,
                ..spell.clone()
            };
            if local.members.is_empty() {
                local.since = None;
                local.crossed = false;
            }
            let key = queue_cursor_key(place);
            batch = batch.expect(key.clone(), as_read(call, &key));
            if queue_changed(self.slices.get(&place), &local) {
                let draft = Draft::in_form(key, CURSOR, place, &local)
                    .map_err(|_| super::refuse(words::INPUT_UNREADABLE, "invalid queue cursor"))?;
                batch = batch.put(draft);
            }
        }
        Ok(batch)
    }
}

fn observations(call: &Call, batch: &mut Batch, queue: &QueueWaitCursor, now: Moment) -> Vec<Seen> {
    let mut ids: BTreeSet<Id> = call
        .rows::<OpenRow>(&kinds::OPEN, &[])
        .into_iter()
        .filter_map(|(key, _)| Some(parted(&key)?.0))
        .collect();
    ids.extend(&queue.members);
    for (bytes, id) in call.rows::<Id>(&CHANGE, &[]) {
        let key = RowKey::new(CHANGE, bytes);
        let is = as_read(call, &key);
        *batch = std::mem::take(batch).expect(key.clone(), is).delete(key);
        ids.insert(id);
    }
    let after = After::of(call, batch);
    ids.into_iter()
        .map(|id| observe(call, &after, id, now))
        .collect()
}

fn observed(call: &Call, mut batch: Batch) -> Result<Batch, Refusal> {
    let queue = Queue::read(call);
    let now = call.cx.at.max(queue.prior.at);
    let seen = observations(call, &mut batch, &queue.prior, now);
    let mut fold = fold(&seen, &queue.prior, now);
    let mut spell = queue_spell(&fold, &queue.prior, queue.slices.is_empty(), now);
    // Use the opening act of the first observed member as the vault-local
    // namespace, not the pass's time or the changing set of waiting ids.
    if spell.issuer.is_none() {
        spell.issuer = spell
            .members
            .first()
            .and_then(|id| call.view.get(&order_key(*id)))
            .map(|row| row.stamp.basis);
    }
    let mark = call.setting_int(&AFTER_MS, AFTER_MS_DEFAULT);
    let mut crossing = Crossing {
        now,
        mark,
        queue: None,
        members: &fold.members,
    };
    let queue_id = crossing
        .due(spell.since, spell.crossed)
        .then(|| queue_crossing_id(&spell))
        .flatten();
    crossing.queue = queue_id.map(|id| (id, &spell));
    let (mut batch, mut flagged) = (batch, Vec::new());
    for seen in seen
        .iter()
        .filter(|seen| !matches!(seen.stand, Stand::Gone))
    {
        let Some(cursor) = fold.next.remove(&seen.id) else {
            continue;
        };
        batch = guarded(call, batch, seen);
        let (written, crossed) = write_order(call, batch, seen, cursor, &crossing)?;
        batch = written;
        flagged.extend(crossed.map(|id| (seen.id, id)));
    }
    if let (Some(id), Some(since)) = (queue_id, spell.since) {
        let row = QueueCrossing {
            id,
            since,
            at: now,
            members: Vec::new(),
        };
        batch = once(call, batch, None, queue_crossing_key(id), &row)?;
        spell.crossed = true;
    }
    batch = notices(
        call,
        batch,
        &flagged,
        queue_id.map(|id| (id, &spell.members)),
    )?;
    queue.write(call, batch, &spell)
}

/// Keep the issuer high-water while there is demand, not a row per tick.
fn queue_changed(read: Option<&QueueWaitCursor>, spell: &QueueWaitCursor) -> bool {
    match read {
        Some(read) => spell != read,
        None => spell.since.is_some(),
    }
}

/// The notices owed for the crossings of one pass, one per bound order that crossed, each beside its order. Where
/// the queue crossed too, its projection for a return destination goes with the notice of the lowest order of that
/// destination that crossed, with both causes; with none, it is anchored to the lowest bound member of that
/// destination. Each destination is shown its own orders alone. Unbound work is counted in the crossing, and told
/// to no one.
fn notices(
    call: &Call,
    mut batch: Batch,
    flagged: &[(Id, Id)],
    queue: Option<(Id, &Vec<Id>)>,
) -> Result<Batch, Refusal> {
    let mut by_target: BTreeMap<Vec<u8>, (Vec<(Id, Id)>, Vec<Id>)> = BTreeMap::new();
    for (order, cause) in flagged {
        if let Some(target) = destination(call, *order) {
            by_target
                .entry(target)
                .or_default()
                .0
                .push((*order, *cause));
        }
    }
    for member in queue
        .map(|(_, members)| members.as_slice())
        .unwrap_or_default()
    {
        if let Some(target) = destination(call, *member) {
            by_target.entry(target).or_default().1.push(*member);
        }
    }
    for (_, (mut own, mut members)) in by_target {
        own.sort();
        members.sort();
        let mut owed: Vec<(Id, Vec<Id>)> = own
            .iter()
            .map(|(order, cause)| (*order, vec![*cause]))
            .collect();
        if let (Some((queue_id, _)), Some(lowest)) = (queue, members.first()) {
            match owed.first_mut() {
                Some((_, causes)) => causes.push(queue_id),
                None => owed.push((*lowest, vec![queue_id])),
            }
        }
        for (anchor, causes) in owed {
            let parts: Vec<Vec<u8>> = [encode(&call.cx.place), anchor.to_stored().to_vec()]
                .into_iter()
                .chain(causes.iter().map(|cause| cause.to_stored().to_vec()))
                .collect();
            let id = Id::of(NOTICE, &parts.iter().map(Vec::as_slice).collect::<Vec<_>>());
            let binding = part(kinds::BINDING, anchor, &[]);
            let is = as_read(call, &binding);
            batch = once(
                call,
                batch.expect(binding, is),
                Some(anchor),
                history_key(anchor, NOTICE_OF, &id.to_stored()),
                &WaitNotice { id, causes },
            )?;
        }
    }
    Ok(batch)
}

/// The order read established reach at this place. For bound work only the
/// Owner or the proved lead may see the history. A non-Owner's queue view
/// never expands to other destinations, even in the same place.
fn visible(call: &Call, id: Id, owner: bool) -> bool {
    if call.row::<OrderRow>(&order_key(id)).is_none() || call.state(id).is_none() {
        return false;
    }
    let key = part(kinds::BINDING, id, &[]);
    if owner || call.view.get(&key).is_none() {
        return true;
    }
    call.row::<BindingSeen>(&key).is_some_and(|bound| {
        bound.placed
            && bound.ticket.target.place == call.cx.place
            && call.cx.actor == call.cx.for_whom
            && call.cx.actor.person_id() == Some(bound.ticket.target.lead)
    })
}

fn queue_member_ids(call: &Call, order: Id, incident: Id) -> Vec<Id> {
    let prefix = queue_member_prefix(incident);
    let mut ids: Vec<Id> = call
        .rows::<Id>(&HISTORY, &prefix)
        .into_iter()
        .filter_map(|(key, id)| {
            let stored = key.strip_prefix(prefix.as_slice())?;
            (Id::from_stored(stored) == Some(id)).then_some(id)
        })
        .collect();
    if let Some(crossing) = call
        .view
        .get(&queue_crossing_key(incident))
        .and_then(|row| row.read_in_form::<QueueCrossing>().ok())
        .filter(|crossing| crossing.id == incident)
    {
        ids.extend(crossing.members);
    }
    if ids.is_empty() {
        ids.push(order);
    }
    ids
}

fn queue_members(call: &Call, order: Id, incident: Id, owner: bool) -> Vec<WaitMember> {
    let target = destination(call, order);
    let ids = queue_member_ids(call, order, incident);
    let shown = ids.into_iter().filter(|id| {
        visible(call, *id, owner)
            && (owner || *id == order || (target.is_some() && destination(call, *id) == target))
    });
    let members = shown.filter_map(|id| {
        let theirs = call
            .row::<WaitMark>(&history_key(id, IN_QUEUE, &incident.to_stored()))
            .filter(|theirs| theirs.id == incident)?;
        Some(member(id, &theirs))
    });
    let mut members: Vec<WaitMember> = members.collect();
    members.sort_by_key(|member| member.order);
    members.dedup_by_key(|member| member.order);
    members
}

/// `gpu.order.read` with the selector `wait`, after the order's own read let the caller see the order: its
/// crossings, and those of the queue it was a member of, each member cut to what the caller is shown, by
/// `(at, id)`.
pub(super) fn history(call: &Call, order: Id) -> Result<Answer, Refusal> {
    let events = events(call, order)
        .ok_or_else(|| super::refuse(words::NO_SUCH_ORDER, "no order of this id is placed here"))?;
    Ok(answer(&WaitHistory { order, events }))
}

/// The same crossings for the history of runs: none of an order whose waits the caller is not shown.
pub(crate) fn waits_of(call: &Call, order: Id) -> Vec<WaitEvent> {
    events(call, order).unwrap_or_default()
}

/// The runs of the order that a serving machine saw begin, by number.
pub(crate) fn proved_starts(call: &Call, order: Id) -> BTreeMap<u16, WaitStart> {
    let rows = call.rows::<WaitStart>(&HISTORY, &history_key(order, START, &[]).key);
    let n = |key: &[u8]| {
        Some(u16::from_be_bytes(
            parted(key)?.1.get(1..)?.try_into().ok()?,
        ))
    };
    rows.into_iter()
        .filter_map(|(key, start)| Some((n(&key)?, start)))
        .collect()
}

/// `None`: the caller is not shown the order's waits.
fn events(call: &Call, order: Id) -> Option<Vec<WaitEvent>> {
    let owner = !call.core.called_by_a_body()
        && call
            .core
            .owners()
            .is_ok_and(|owners| call.cx.actor_is_owner(&owners));
    if !visible(call, order, owner) {
        return None;
    }
    let open = call
        .row::<OpenRow>(&part(kinds::OPEN, order, &[]))
        .is_some();
    let cancelled = call
        .row::<CancelRow>(&part(kinds::CANCEL, order, &[]))
        .is_some();
    let cursor = call
        .row::<OrderWaitCursor>(&cursor_key(order))
        .unwrap_or_default();
    let proved = call
        .row::<WaitStart>(&start_key(order, cursor.assigned))
        .is_some();
    let goes_on = open && !cancelled && !cursor.started && !proved && cursor.since.is_some();
    let mut events = Vec::new();
    for (_, mark) in call.rows::<WaitMark>(&HISTORY, &history_key(order, OWN, &[]).key) {
        let active = goes_on && cursor.generation == mark.generation;
        events.push(WaitEvent {
            id: mark.id,
            queue: false,
            since: mark.since,
            at: mark.at,
            active,
            members: vec![member(order, &mark)],
        });
    }
    // The queue's rows lie at the vault's level and name their members by id: each member is shown only where the
    // caller is shown that order, read now.
    let queue = call
        .view
        .get(&queue_cursor_key(
            call.view
                .get(&order_key(order))
                .expect("authorised order")
                .place,
        ))
        .and_then(|row| row.read_in_form::<QueueWaitCursor>().ok())
        .unwrap_or_default();
    for (_, mark) in call.rows::<WaitMark>(&HISTORY, &history_key(order, IN_QUEUE, &[]).key) {
        let members = queue_members(call, order, mark.id, owner);
        let active = queue.since.is_some() && queue_crossing_id(&queue) == Some(mark.id);
        events.push(WaitEvent {
            id: mark.id,
            queue: true,
            since: mark.since,
            at: mark.at,
            active,
            members,
        });
    }
    events.sort_by_key(|event| (event.at, event.id));
    Some(events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn waits(in_flight: bool, placed_now: bool, word: Name) -> Stand {
        let blocked = vec![Blocker {
            word,
            machine: None,
            key: None,
            clears_at: None,
        }];
        Stand::Waits(Waiting {
            blocked,
            in_flight,
            placed_now,
        })
    }

    /// The first spell counts from the opening, however late it is seen; an unchanged wait, a requeue and an
    /// assignment after a retry's wait alone keep it; a start ends the order's spells for good.
    #[test]
    fn an_order_spell_keeps_its_age_until_progress_or_a_start() {
        let mut cursor = OrderWaitCursor::default();
        order_spell(
            &mut cursor,
            &waits(false, false, words::CAP_FULL),
            Moment(5),
            Moment(90),
        );
        assert_eq!(
            (cursor.generation, cursor.since, cursor.held),
            (1, Some(Moment(5)), true)
        );
        order_spell(
            &mut cursor,
            &waits(false, false, words::MACHINE_NOT_READY),
            Moment(5),
            Moment(120),
        );
        assert_eq!(
            (cursor.generation, cursor.since),
            (1, Some(Moment(5))),
            "a changed reason is no new spell"
        );
        // The cap cleared and the order was placed: the blocked spell closes, the watch of its first start begins.
        order_spell(
            &mut cursor,
            &waits(true, true, words::ATTEMPT_OPEN),
            Moment(5),
            Moment(150),
        );
        assert_eq!(
            (cursor.generation, cursor.since, cursor.cleared),
            (2, Some(Moment(150)), true)
        );
        order_spell(
            &mut cursor,
            &waits(true, false, words::ATTEMPT_OPEN),
            Moment(5),
            Moment(180),
        );
        assert_eq!(
            (cursor.generation, cursor.since),
            (2, Some(Moment(150))),
            "a look-up is no new spell"
        );
        // It falls back before any start: a wait of its own, from that pass.
        order_spell(
            &mut cursor,
            &waits(false, false, words::RETRY_NOT_BEFORE),
            Moment(5),
            Moment(210),
        );
        assert_eq!(
            (cursor.generation, cursor.since, cursor.held),
            (3, Some(Moment(210)), false)
        );
        // Placed again after a retry's wait alone: no progress, the same spell.
        order_spell(
            &mut cursor,
            &waits(true, true, words::ATTEMPT_OPEN),
            Moment(5),
            Moment(240),
        );
        order_spell(
            &mut cursor,
            &waits(false, false, words::RETRY_NOT_BEFORE),
            Moment(5),
            Moment(270),
        );
        assert_eq!((cursor.generation, cursor.since), (3, Some(Moment(210))));
        cursor.started = true;
        order_spell(
            &mut cursor,
            &waits(false, false, words::CAP_FULL),
            Moment(5),
            Moment(300),
        );
        assert_eq!(
            (cursor.generation, cursor.since),
            (3, None),
            "no spell after a start"
        );
    }

    /// The backlog reaches back through members that left while another already waited, and not over a gap.
    #[test]
    fn a_backlog_reaches_back_only_over_stretches_that_meet() {
        let stretches = [
            (Moment(10), Moment(40)),
            (Moment(0), Moment(15)),
            (Moment(50), Moment(60)),
        ];
        assert_eq!(reached(Moment(30), &stretches), Moment(0));
        assert_eq!(
            reached(Moment(45), &stretches),
            Moment(45),
            "a known empty gap from 40 to 45"
        );
    }

    /// Reasons are shown by machine (none first), word, key and moment, each once, and never for a machine the
    /// order's limits exclude.
    #[test]
    fn reasons_are_shown_sorted_once_and_only_for_allowed_machines() {
        use crate::forms::{Limits, OrderClass, Request, Wait, Wishes};
        let (one, two) = (
            Id::of(ORDER_SPELL, &[b"one".as_slice()]),
            Id::of(ORDER_SPELL, &[b"two".as_slice()]),
        );
        let order = OrderRow {
            workload: one,
            request: Request::default(),
            cutoff_ms: None,
            limits: Limits {
                machines: vec![one],
                ..Limits::default()
            },
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::Open,
            retry_on: Vec::new(),
            rent_from: None,
            after: None,
            output_to: None,
            network: crate::forms::NETWORK_NONE,
            placed_at: Moment(0),
        };
        let reason = |word: Name, machine: Option<Id>| Blocker {
            word,
            machine,
            key: None,
            clears_at: None,
        };
        let blocked = [
            reason(words::MACHINE_NOT_READY, Some(one)),
            reason(words::NOT_THIS_MACHINE, Some(two)),
            reason(words::CAP_FULL, None),
            reason(words::MACHINE_NOT_READY, Some(one)),
        ];
        assert_eq!(
            shown(&order, &blocked),
            vec![
                reason(words::CAP_FULL, None),
                reason(words::MACHINE_NOT_READY, Some(one))
            ]
        );
    }

    /// One observation of an order in a generated run: blocked (by a condition, or only by a retry's time), placed
    /// with no start (by this pass or before), started, or over.
    #[derive(Clone, Debug)]
    enum Step {
        Blocked(bool),
        Placed(bool),
        Started,
        Over,
    }

    fn step() -> impl Strategy<Value = (Step, u64)> {
        let stand = prop_oneof![
            any::<bool>().prop_map(Step::Blocked),
            any::<bool>().prop_map(Step::Placed),
            Just(Step::Started),
            Just(Step::Over),
        ];
        (stand, 0..90_000u64)
    }

    fn order(n: usize) -> Id {
        Id::of(ORDER_SPELL, &[(n as u64).to_be_bytes().as_slice()])
    }

    fn seen_as(id: Id, stand: Stand, opened: Moment, cursor: Option<OrderWaitCursor>) -> Seen {
        let starts = match stand {
            Stand::Running => BTreeMap::from([(1, opened)]),
            _ => BTreeMap::new(),
        };
        let attempts = BTreeSet::new();
        Seen {
            id,
            stand,
            opened,
            starts,
            cursor,
            attempts,
        }
    }

    proptest! {
        /// Whatever an order goes through, each of its spells crosses at most once and none after a start, and a
        /// spell never begins before the order opened nor after the pass that sees it.
        #[test]
        fn an_order_crosses_at_most_once_a_spell_and_never_after_a_start(
            mark in 0..200_000u64,
            steps in proptest::collection::vec(step(), 1..40),
        ) {
            let (opened, mut now) = (Moment(1_000), Moment(1_000));
            let (mut cursor, mut crossed) = (OrderWaitCursor::default(), BTreeSet::new());
            for (step, later) in steps {
                now = Moment(now.0 + later);
                let word = |held| if held { words::CAP_FULL } else { words::RETRY_NOT_BEFORE };
                let stand = match step {
                    Step::Blocked(held) => waits(false, false, word(held)),
                    Step::Placed(placed_now) => waits(true, placed_now, words::ATTEMPT_OPEN),
                    Step::Started => Stand::Running,
                    Step::Over => Stand::Over(now),
                };
                cursor.started |= matches!(stand, Stand::Running);
                let generation = cursor.generation;
                order_spell(&mut cursor, &stand, opened, now);
                prop_assert!(cursor.generation >= generation);
                if let Some(since) = cursor.since {
                    prop_assert!(opened <= since && since <= now && !cursor.started);
                }
                if cursor.since.is_some_and(|since| !cursor.crossed && now.0 - since.0 >= mark) {
                    cursor.crossed = true;
                    prop_assert!(crossed.insert(cursor.generation), "one crossing a spell");
                }
                if matches!(stand, Stand::Over(_)) {
                    break;
                }
            }
        }

        /// Whatever comes into the queue and leaves it, by a cancel or a start, each spell of the queue crosses at
        /// most once, a later spell never begins before an earlier one, and a backlog that only goes on waiting
        /// begins no new spell.
        #[test]
        fn the_queue_crosses_at_most_once_a_spell_and_its_start_never_moves_back(
            mark in 0..200_000u64,
            steps in proptest::collection::vec((0..4u8, 1..60_000u64, 0..60_000u64), 1..40),
        ) {
            let mut now = Moment(10_000);
            let mut read = None::<QueueWaitCursor>;
            let mut cursors = BTreeMap::<Id, OrderWaitCursor>::new();
            let mut open = BTreeMap::<Id, Moment>::new();
            let mut gone = BTreeMap::<Id, Stand>::new();
            let (mut crossed, mut last) = (BTreeSet::new(), None::<(u32, Moment)>);
            for (n, (op, later, back)) in steps.into_iter().enumerate() {
                let between = Moment(now.0 + back.min(later));
                now = Moment(now.0 + later);
                match (op, open.keys().next().copied()) {
                    (0, _) => {
                        open.insert(order(n), between);
                    }
                    (1, Some(id)) => {
                        open.remove(&id);
                        gone.insert(id, Stand::Over(between));
                    }
                    (2, Some(id)) => {
                        open.remove(&id);
                        gone.insert(id, Stand::Running);
                    }
                    _ => {}
                }
                let queue = read.clone().unwrap_or_default();
                let waiting = open.iter().map(|(id, opened)| {
                    let stand = waits(false, false, words::CAP_FULL);
                    seen_as(*id, stand, *opened, cursors.get(id).cloned())
                });
                let left = queue.members.iter().filter_map(|id| {
                    let stand = gone.remove(id)?;
                    let at = match stand { Stand::Over(at) => at, _ => between };
                    Some(seen_as(*id, stand, at, cursors.get(id).cloned()))
                });
                let seen: Vec<Seen> = waiting.collect::<Vec<_>>().into_iter().chain(left).collect();
                let fold = fold(&seen, &queue, now);
                let mut spell = queue_spell(&fold, &queue, read.is_none(), now);
                if let Some(since) = spell.since {
                    prop_assert!(since <= now);
                    if let Some((generation, before)) = last {
                        prop_assert!(spell.generation > generation || since == before);
                        prop_assert!(since >= before, "a later spell begins no earlier");
                    }
                    let only_waits = op == 3 || (op != 0 && seen.len() == open.len());
                    if only_waits && queue.since.is_some() && !open.is_empty() {
                        let same = spell.generation == queue.generation;
                        prop_assert!(same, "waiting on is no new spell");
                    }
                    last = Some((spell.generation, since));
                }
                if spell.since.is_some_and(|since| !spell.crossed && now.0 - since.0 >= mark) {
                    spell.crossed = true;
                    prop_assert!(crossed.insert(spell.generation), "one crossing a spell");
                }
                cursors.extend(fold.next);
                if queue_changed(read.as_ref(), &spell) {
                    read = Some(spell);
                }
            }
        }
    }
}
