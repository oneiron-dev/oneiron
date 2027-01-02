//! One serving turn carries a slice of a peer's pass. Until the last slice
//! leaves, the cursor belongs to this host alone: the path has not taken a
//! hand-over, and no applied word for it can advance the feed.
//!
//! Each slice is a lot: the other machine applies it when it comes and says so,
//! and no more lots than [`MAX_LOTS_IN_FLIGHT`] leave before that word. So neither
//! machine holds more of a pass than those, however large the vault is. Only a word
//! that is long overdue lets one more leave ([`PATIENCE`]).
use crate::{Carriage, Gate, Handed, MachineId, Pass, ReceiveReport, Run, Times, frame};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_gate::receive::{AskSender, HeldByPeer, JudgedBy, Outgoing, RetentionMark};
use core_replica::path::Port;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

// Give a newly met peer a short first turn even on a modest copy. A large
// backlog then amortizes the door's connection and proof over bigger slices.
pub(super) const FIRST: usize = 128;
/// What a lot holds at most: so many units, of so many bytes together. One unit alone may be larger.
pub(super) const MAX_LOT_UNITS: usize = 512;
pub(super) const MAX_LOT_BYTES: usize = 4 * 1024 * 1024;
/// The lots under way to one machine at most, each until that machine's word for it.
const MAX_LOTS_IN_FLIGHT: usize = 2;
/// How often the plan is asked for more units of one lot, at most. It counts the rows that stay on this machine
/// among those it looks at, so it may give few units, or none, before it is through.
const LOOKS_A_LOT: usize = 8;
/// After so many waits in a row without a word the pass begins again: the other machine may have lost what it was
/// handed. Each wait before lets one lot more be under way, because it may only be slow, or of a version that takes a
/// pass at its end and says no word for a lot.
pub(super) const PATIENCE: usize = 6;
/// The longest such wait, in first waits ([`crate::Carriage::longest_pause_ms`]). They double each time a pass begins
/// again, until one is applied: a path that is slow for a lot is then given the time it takes.
const LONGEST_LOT_WAIT: u64 = 60;

/// A hand-over whose end is not in is taken to go on for so long after its newest unit came.
const STILL_COMES: Duration = Duration::from_secs(5);

/// The changes of a few commits: at most this many rows cross, each way, also in a turn that yields to a
/// line at the door, and also before the word for the hand-over before them. Half a lot:
/// a line that comes meanwhile waits less behind them than behind a large lot.
pub(super) const FEW: usize = 256;

/// So many hand-overs of a few changes in a row that each held the loop longer than the door's quiet lasts say
/// that the path is slow. One alone may be the machine's load.
const SLOW: u8 = 2;

/// What one turn carries between this machine and the others: no turn carries nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Carry {
    /// All that is owed, each way.
    All,
    /// The turn yields to the door: the words, and the changes of a few commits. Bulk waits.
    Few,
}

/// The lots of a pass that are under way to the other machine, and the waits for its word.
struct Flight {
    /// Each lot by the commit it was cut at and the units of that cut up to its end. Those of a cut that was dropped
    /// are under way like the others.
    lots: Vec<(u64, usize)>,
    /// How long one wait lasts, and the moment the first one in a row began, in milliseconds of the host's clock.
    wait_ms: u64,
    waits_from: u64,
}

impl Flight {
    fn new(wait_ms: u64) -> Flight {
        Flight {
            lots: Vec::new(),
            wait_ms,
            waits_from: 0,
        }
    }

    /// The moment at which so many waits in a row are over.
    fn after(&self, waits: usize) -> u64 {
        let waited = self.wait_ms.saturating_mul(waits as u64);
        self.waits_from.saturating_add(waited)
    }

    /// The moment the next lot may leave: 0, at once, while few are under way. Behind the last one none does before the
    /// pass begins again.
    fn next_try(&self, last_left: bool) -> u64 {
        let waits = if last_left {
            PATIENCE
        } else {
            (self.lots.len() + 1).saturating_sub(MAX_LOTS_IN_FLIGHT)
        };
        if waits == 0 { 0 } else { self.after(waits) }
    }

    /// True when the pass is to begin again, for want of a word.
    fn is_lost(&self, last_left: bool, now: u64) -> bool {
        (last_left || !self.lots.is_empty()) && now >= self.after(PATIENCE)
    }

    fn leaves(&mut self, lot: (u64, usize), now: u64) {
        if self.lots.is_empty() {
            self.wait_anew(now, 0);
        }
        self.lots.push(lot);
    }

    /// The word for a lot speaks for those before it. One that names no lot under way does nothing.
    fn answered(&mut self, lot: (u64, usize), now: u64) {
        if self.lots.contains(&lot) {
            self.lots.retain(|sent| *sent > lot);
            self.wait_anew(now, 0);
        }
    }

    /// The other machine is at work on what it was handed: the waits begin anew, once a slow path has carried `bytes`.
    fn wait_anew(&mut self, now: u64, bytes: u64) {
        let carried_ms = bytes.saturating_mul(1_000) / crate::SLOW_PATH_BYTES;
        self.waits_from = self.waits_from.max(now.saturating_add(carried_ms));
    }
}

/// A pass that leaves in lots, until the other machine's word that it applied the last of them.
pub(super) struct Sending {
    plan: Outgoing,
    sent: usize,
    /// The turn before this one sent the first slice of the pass, and it was a short one.
    starts: bool,
    began: Instant,
    flight: Flight,
    /// The other machine refused units of this pass, which is in `Handed::flying` only once all of it left.
    refused: bool,
}

impl Sending {
    pub(super) fn next_try(&self) -> u64 {
        self.flight.next_try(self.plan.finished())
    }

    /// The units of the next lot: `most` of them at most, and of no more than `room` bytes together unless it is one
    /// alone. `None` abandons the cut.
    fn next_lot(
        &mut self,
        gate: &Gate,
        peer: MachineId,
        now: Times,
        most: usize,
        mut room: usize,
    ) -> Option<Vec<Vec<u8>>> {
        let mut units = Vec::new();
        for _ in 0..LOOKS_A_LOT {
            let before = self.plan.place();
            let more = self.plan.next_lot(gate, now, most - units.len(), room)?;
            let bytes: usize = more.iter().map(Vec::len).sum();
            if bytes > room && !units.is_empty() {
                // The first unit of a look is given whatever its size. This one begins the next lot: it is looked
                // up again there and not kept till then, because its row may be erased meanwhile.
                let mut again = gate.outgoing_from_cursor(peer, now, before?).ok()?;
                again.go_on_from(&mut self.plan);
                self.plan = again;
                break;
            }
            room = room.saturating_sub(bytes);
            units.extend(more);
            // Only a pass over the whole vault can go back to where a look began.
            let looked_enough = before.is_none() && !units.is_empty();
            if units.len() == most || room == 0 || looked_enough || self.plan.finished() {
                break;
            }
        }
        Some(units)
    }
}

pub(super) struct Part {
    pub(super) at: u64,
    began: Instant,
    wants: Id,
    /// What a cut's units were judged by.
    by: Option<Arc<JudgedBy>>,
    /// Whether this pass is a full scan, a feed delta, or a `Beyond` upgrade.
    kind: crate::PassKind,
    /// Receiver [`RetentionMark`] required for this pass when `Beyond` skipped held rows.
    beyond_requires: Option<RetentionMark>,
    pub(super) left_out: usize,
    pub(super) finished: bool,
    pub(super) units: Vec<Vec<u8>>,
    offset: usize,
    refused: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Ack {
    Current,
    Waiting,
    Overdue,
}

impl Carriage {
    pub(super) fn doubled(self, ms: u64) -> u64 {
        ms.saturating_mul(2)
            .clamp(self.first_pause_ms, self.longest_pause_ms)
    }
}

impl Handed {
    pub(super) fn ack(&self, now: Times) -> Ack {
        if self.sent <= self.applied {
            Ack::Current
        } else if now.authority.0 < self.again_at {
            Ack::Waiting
        } else {
            Ack::Overdue
        }
    }

    pub(super) fn note_sent(&mut self, end: Part, ack: Ack, now: Times, carriage: Carriage) {
        // A peer needs time to apply a large pass. Retrying it after the minimum
        // delay can keep the door busy replaying the same backlog.
        const AGAIN_PER_COST: u64 = 10;
        let cost = u64::try_from(end.began.elapsed().as_millis())
            .unwrap_or(u64::MAX)
            .saturating_mul(AGAIN_PER_COST);
        let longest = carriage.longest_pause_ms.max(carriage.first_pause_ms);
        let first = cost.clamp(carriage.first_pause_ms, longest);
        self.again_ms = match ack {
            Ack::Current => first,
            Ack::Waiting => self.again_ms.max(first),
            Ack::Overdue => carriage.doubled(self.again_ms).max(first),
        };
        self.sent = Some(end.at);
        self.again_at = now.authority.0.saturating_add(self.again_ms);
        let flown = crate::Flown {
            wants: Some(end.wants),
            owes: end.owes(),
            by: end.by,
            kind: end.kind,
        };
        self.flying.insert(end.at, flown);
        while self.flying.len() > crate::FLYING_KEPT {
            self.flying.pop_first();
        }
    }

    /// Only a word for a finished send can advance the base. In particular,
    /// an answer arriving during a retry makes the rest of that retry moot.
    ///
    /// R2-01 retention continuity invariant:
    /// - `Full`: establishes `(applied_by, applied_retained)` only when clean and the receiver
    ///   confirmed a consistent `RetentionMark` across the entire pass.
    /// - `Changes`: NEVER establishes a new baseline when `applied_retained` is absent (e.g. after
    ///   relink), and NEVER replaces `applied_retained` with a different mark; any mismatch clears
    ///   `applied_by` / `applied_retained` so future upgrades run a full pass.
    /// - `Beyond(req)`: advances `applied_by` only when clean and the receiver confirmed `Some(req)`.
    pub(super) fn accept_applied(&mut self, at: u64, retained: Option<RetentionMark>) -> bool {
        if self.applied >= Some(at) {
            return false;
        }
        let Some(flown) = self.flying.remove(&at) else {
            return false;
        };
        self.applied = Some(at);
        (self.applied_wants, self.applied_owes) = (flown.wants, flown.owes);
        let clean = flown.owes.is_none();
        match flown.kind {
            crate::PassKind::Full => {
                if clean
                    && flown.by.is_some()
                    && let Some(mark) = retained
                {
                    self.applied_by = flown.by;
                    self.applied_retained = Some(mark);
                } else {
                    self.applied_by = None;
                    self.applied_retained = None;
                }
            }
            crate::PassKind::Changes => {
                if clean
                    && self.applied_retained.is_some()
                    && retained == self.applied_retained
                    && flown.by.is_some()
                {
                    self.applied_by = flown.by;
                } else {
                    self.applied_by = None;
                    self.applied_retained = None;
                }
            }
            crate::PassKind::Beyond(required) => {
                if clean && flown.by.is_some() && retained == Some(required) {
                    self.applied_by = flown.by;
                    self.applied_retained = Some(required);
                } else {
                    self.applied_by = None;
                    self.applied_retained = None;
                }
            }
        }
        self.flying.retain(|commit, _| *commit > at);
        self.clear_start(at);
        if self
            .sending
            .as_ref()
            .is_some_and(|lot| lot.plan.commit() <= at)
        {
            self.sending = None;
        }
        true
    }

    /// The other machine's word for a lot lets the next one leave. It moves no progress.
    pub(super) fn lot_applied(&mut self, rest: &[u8], now: Times) {
        if let Some((at, through, [])) = position(rest)
            && let Some(lot) = &mut self.sending
        {
            lot.flight.answered((at, through), now.authority.0);
        }
    }

    /// The other machine is given `bytes` that a row it was handed names. Its word for that lot comes behind them and
    /// behind what else it asked for with them.
    pub(super) fn gave_piece(&mut self, now: Times, bytes: usize) {
        if let Some(lot) = &mut self.sending {
            let bytes = crate::PIECES_ASKED_BYTES.max(bytes as u64);
            lot.flight.wait_anew(now.authority.0, bytes);
        }
    }

    pub(super) fn refused(&mut self, at: u64) {
        if let Some(lot) = self.sending.as_mut().filter(|lot| lot.plan.commit() == at) {
            lot.refused = true;
        }
        if let Some(flown) = self.flying.get_mut(&at) {
            flown.owes = Some(crate::REFUSED_OWES);
        } else if self.applied == Some(at) {
            self.applied_owes = Some(crate::REFUSED_OWES);
        }
    }

    /// Receiver reported its [`RetentionMark`] no longer matches a `Beyond` handover (e.g. after a
    /// local RP-7 eviction): clear cached held state and retry immediately with a full pass.
    pub(super) fn beyond_stale(&mut self, at: u64) {
        self.applied_by = None;
        self.applied_retained = None;
        self.flying.remove(&at);
        self.flying.values_mut().for_each(|flown| flown.by = None);
        if self
            .sending
            .as_ref()
            .is_some_and(|lot| lot.plan.commit() == at)
        {
            self.sending = None;
        }
        if self.sent == Some(at) {
            self.sent = None;
            self.again_at = 0;
        }
    }

    // An unfinished send is not in flying. Its start nevertheless belongs to
    // this commit across refusals and retries from offset zero.
    fn announcing(&self, at: u64) -> bool {
        self.handing < Some(at) && crate::door::tracing()
    }

    fn start(&mut self, peer: MachineId, at: u64) {
        crate::door::trace_commit("handing", peer, at);
        self.handing = Some(at);
    }

    fn clear_start(&mut self, at: u64) {
        if self.handing <= Some(at) {
            self.handing = None;
        }
    }

    pub(super) fn note_empty(&mut self, peer: MachineId, part: &Part) {
        self.applied = Some(part.at);
        self.applied_wants = Some(part.wants);
        self.applied_owes = part.owes();
        match part.kind {
            crate::PassKind::Full => {
                // An unacknowledged empty Full pass receives no receiver RetentionMark; never
                // carry forward an earlier baseline mark.
                self.applied_by = None;
                self.applied_retained = None;
            }
            crate::PassKind::Changes => {
                if self.applied_retained.is_some() && part.owes().is_none() {
                    self.applied_by.clone_from(&part.by);
                } else {
                    self.applied_by = None;
                    self.applied_retained = None;
                }
            }
            crate::PassKind::Beyond(_) => {
                self.applied_by = None;
                self.applied_retained = None;
            }
        }
        self.flying.retain(|at, _| *at > part.at);
        self.retry_at = 0;
        if part.left_out == 0 {
            self.clear_start(part.at);
            crate::door::trace_commit("current", peer, part.at);
        }
    }

    pub(super) fn back_off(&mut self, now: Times, pause_ms: u64) {
        self.sending = None;
        self.sent = None;
        self.pause_ms = pause_ms;
        self.retry_at = now.authority.0.saturating_add(pause_ms);
    }

    /// Clears transport backoff and any unfinished send cursor after a network peer link
    /// (re)connects, keeping `applied` intact so every unacknowledged row leaves on the next turn.
    pub(super) fn reset_for_relink(&mut self) {
        self.sending = None;
        self.sent = None;
        self.again_at = 0;
        self.pause_ms = 0;
        self.retry_at = 0;
        self.slow = 0;
        // An older copy may link again behind the same key: what it holds of the hand-over before is not built on.
        self.applied_by = None;
        self.applied_retained = None;
        self.flying.values_mut().for_each(|flown| flown.by = None);
        self.relinked = true;
    }

    pub(super) fn reconnect(
        &mut self,
        path: &mut impl core_replica::path::Port,
        from: MachineId,
        peer: MachineId,
        serving: bool,
    ) -> Result<(), core_base::register::Refusal> {
        if !serving {
            // A direct turn after a stop starts a whole pass at the applied base.
            self.sending = None;
        } else if self.pause_ms > 0 {
            // Check the path and the door's proof before asking the Gate to plan.
            path.send(from, peer, Vec::new())?;
            (self.pause_ms, self.retry_at) = (0, 0);
        }
        Ok(())
    }

    /// Notes how long a hand-over of `count` units held the loop. A large lot may take long on any path.
    pub(super) fn held_the_loop(&mut self, count: usize, took: Duration) {
        if took <= crate::door::DOOR_QUIET {
            self.slow = 0;
        } else if count <= FEW {
            self.slow = self.slow.saturating_add(1);
        }
    }

    pub(super) fn is_slow(&self) -> bool {
        self.slow >= SLOW
    }

    /// True when the changes of a few commits are all that `peer` is owed ([`FEW`]): the next pass is over
    /// changes alone, no lot is under way, and no line would wait long behind them on this path.
    pub(super) fn owes_few(&self, gate: &Gate, peer: MachineId, now: Times) -> bool {
        let base = self.applied.zip(self.applied_wants);
        !self.is_slow()
            && self.sending.is_none()
            && self.applied_owes.is_none()
            && gate.owes_at_most(peer, now, base, FEW)
    }

    pub(super) fn starting(&self) -> bool {
        self.sending
            .as_ref()
            .is_some_and(|s| s.starts && s.next_try() == 0)
    }

    fn note_pass(&self, peer: MachineId, pass: Pass, passes: &mut Vec<(MachineId, Pass)>) {
        if let Pass::Full { why, looked } = &pass
            && self.applied.is_some()
        {
            eprintln!(
                "host.send: the whole vault passed over for the machine {} ({looked} rows): {why}",
                peer.0.to_hex()
            );
        }
        passes.push((peer, pass));
    }

    fn plan(&mut self, gate: &Gate, peer: MachineId, now: Times) -> Option<Outgoing> {
        let base = self.applied.zip(self.applied_wants);
        let owes = self.applied_owes;
        let held =
            self.applied_by
                .clone()
                .zip(self.applied_retained)
                .map(|(judged_by, retained)| HeldByPeer {
                    judged_by,
                    retained,
                });
        let start = self
            .announcing(gate.seq())
            .then_some(|at| self.start(peer, at));
        gate.outgoing_beyond(peer, now, base, owes, held.as_ref(), start)
            .ok()
    }

    /// Begins the next pass at the last applied base.
    fn begin(
        &mut self,
        gate: &Gate,
        peer: MachineId,
        now: Times,
        few: bool,
        passes: &mut Vec<(MachineId, Pass)>,
    ) -> Option<(Outgoing, Instant)> {
        let began = Instant::now();
        let plan = self.plan(gate, peer, now)?;
        // Few changes can widen (a list of holders brings the parts of its
        // row): then this is a large lot after all, and waits as one.
        if few && plan.pass().looked() > FEW {
            self.slow = SLOW;
            return None;
        }
        self.note_pass(peer, plan.pass().clone(), passes);
        Some((plan, began))
    }

    /// All that `peer` is owed, in one hand-over: while the loop does not serve.
    pub(super) fn whole(
        &mut self,
        gate: &Gate,
        peer: MachineId,
        now: Times,
        passes: &mut Vec<(MachineId, Pass)>,
    ) -> Part {
        let began = Instant::now();
        let base = self.applied.zip(self.applied_wants);
        let all = gate.units_owed(peer, now, base, self.applied_owes);
        if !all.units.is_empty() && self.announcing(gate.seq()) {
            self.start(peer, gate.seq());
        }
        let kind = match &all.pass {
            Pass::Full { .. } => crate::PassKind::Full,
            Pass::Changes { .. } => crate::PassKind::Changes,
        };
        self.note_pass(peer, all.pass, passes);
        Part {
            at: gate.seq(),
            began,
            wants: all.wants,
            by: None,
            kind,
            beyond_requires: None,
            left_out: all.left_out,
            finished: true,
            units: all.units,
            offset: 0,
            refused: false,
        }
    }

    /// The next lot of what `peer` is owed, while the loop serves; none before the moment it may leave. The first
    /// waits for a word last `wait_ms` each.
    pub(super) fn part(
        &mut self,
        gate: &Gate,
        peer: MachineId,
        now: Times,
        few: bool,
        mut wait_ms: u64,
        passes: &mut Vec<(MachineId, Pass)>,
    ) -> Option<Part> {
        let moment = now.authority.0;
        match &self.sending {
            // The next pass begins at the last applied base, never at an offset the other machine may not have reached.
            Some(lot) if lot.flight.is_lost(lot.plan.finished(), moment) => {
                let longest = wait_ms.saturating_mul(LONGEST_LOT_WAIT);
                wait_ms = lot.flight.wait_ms.saturating_mul(2).min(longest);
                self.sending = None;
            }
            Some(lot) if moment < lot.next_try() => return None,
            _ => {}
        }
        let mut lot = match self.sending.take() {
            Some(lot) => lot,
            None => {
                let (plan, began) = self.begin(gate, peer, now, few, passes)?;
                Sending {
                    plan,
                    sent: 0,
                    starts: false,
                    began,
                    flight: Flight::new(wait_ms),
                    refused: false,
                }
            }
        };
        let most = if lot.sent == 0 && self.applied.is_none() {
            FIRST
        } else {
            MAX_LOT_UNITS
        };
        let Some(units) = lot.next_lot(gate, peer, now, most, MAX_LOT_BYTES) else {
            // A cut invalidated between turns is dropped, not closed. Start again
            // from the last applied base, never from an unacknowledged offset, and
            // behind the lots of it that are still under way.
            let (plan, began) = self.begin(gate, peer, now, false, passes)?;
            self.sending = Some(Sending {
                plan,
                sent: 0,
                starts: false,
                began,
                refused: false,
                ..lot
            });
            return None;
        };
        let beyond_requires = lot.plan.beyond_requires();
        let kind = match (beyond_requires, lot.plan.pass()) {
            (Some(req), _) => crate::PassKind::Beyond(req),
            (None, Pass::Full { .. }) => crate::PassKind::Full,
            (None, Pass::Changes { .. }) => crate::PassKind::Changes,
        };
        let part = Part {
            at: lot.plan.commit(),
            began: lot.began,
            wants: lot.plan.wants(),
            by: Some(lot.plan.judged_by().clone()),
            kind,
            beyond_requires,
            left_out: lot.plan.left_out(),
            finished: lot.plan.finished(),
            units,
            offset: lot.sent,
            refused: lot.refused,
        };
        // A pass that left in one slice is a hand-over like any other: its word is waited for in `Handed::sent`.
        if !part.finished || part.offset > 0 {
            lot.sent += part.units.len();
            // A pass that looks at many rows and sends few is not starting for all of its turns.
            lot.starts = part.offset == 0 && (1..=FIRST).contains(&lot.sent);
            if part.has_frames() {
                lot.flight.leaves((part.at, lot.sent), moment);
            }
            self.sending = Some(lot);
        }
        Some(part)
    }
}

impl Part {
    pub(super) fn empty_pass(&self) -> bool {
        self.beyond_requires.is_none() && self.finished && self.offset == 0 && self.units.is_empty()
    }

    pub(super) fn starts_lot(&self) -> bool {
        self.offset == 0
            && (!self.units.is_empty() || (self.finished && self.beyond_requires.is_some()))
    }

    /// Why the other machine is owed the whole vault again once it applied this pass, when it is.
    fn owes(&self) -> Option<&'static str> {
        if self.refused {
            Some(crate::REFUSED_OWES)
        } else {
            (self.left_out > 0).then_some(crate::LEFT_OUT_OWES)
        }
    }

    pub(super) fn has_frames(&self) -> bool {
        !self.units.is_empty()
            || (self.offset > 0 && self.finished)
            || (self.offset == 0 && self.finished && self.beyond_requires.is_some())
    }

    fn frames(&self) -> Vec<Vec<u8>> {
        if !self.has_frames() {
            return Vec::new();
        }
        let beyond = (self.offset == 0)
            .then_some(self.beyond_requires)
            .flatten()
            .map(|mark| frame::beyond(self.at, mark));
        if self.offset == 0 {
            if self.units.is_empty() && beyond.is_none() {
                return Vec::new();
            }
            if self.finished {
                return beyond
                    .into_iter()
                    .chain(std::iter::once(frame::commit(frame::AT, self.at)))
                    .chain(self.units.iter().map(|unit| frame::of(frame::UNIT, unit)))
                    .collect();
            }
        }
        let mut frames: Vec<_> = beyond
            .into_iter()
            .chain(
                self.units
                    .iter()
                    .enumerate()
                    .map(|(i, unit)| numbered(frame::PART, self.at, self.offset + i, unit)),
            )
            .collect();
        if self.finished {
            frames.push(numbered(
                frame::END,
                self.at,
                self.offset + self.units.len(),
                &[],
            ));
        }
        frames
    }
}

// Each unit identifies its lot and position independently. A missing part,
// a retry from zero or a different sender's frames cannot close a prefix.
fn numbered(kind: u8, at: u64, index: usize, bytes: &[u8]) -> Vec<u8> {
    [
        &[kind][..],
        &at.to_le_bytes(),
        &(index as u64).to_le_bytes(),
        bytes,
    ]
    .concat()
}

fn position(rest: &[u8]) -> Option<(u64, usize, &[u8])> {
    let (at, rest) = rest.split_first_chunk::<8>()?;
    let (index, bytes) = rest.split_first_chunk::<8>()?;
    Some((
        u64::from_le_bytes(*at),
        usize::try_from(u64::from_le_bytes(*index)).ok()?,
        bytes,
    ))
}

/// A message of the path, with the machine it came from.
type Message = (MachineId, Vec<u8>);

/// What arrived, in two for a turn that yields to the door: what it takes in, and what waits for a whole turn.
/// A word on this machine's own hand-overs never waits. What else one sender handed stays together, in its
/// order: it is taken in when it is at most [`FEW`] units, and waits when it is more or holds bulk (a slice of
/// a lot, an ask for a piece of large bytes, a piece).
pub(super) fn few_of(arrived: Vec<Message>) -> (Vec<Message>, Vec<Message>) {
    let mut units = BTreeMap::<MachineId, usize>::new();
    for (from, message) in &arrived {
        *units.entry(*from).or_default() += match message.first() {
            _ if is_word(message) => 0,
            Some(&(frame::AT | frame::BEYOND)) => 0,
            Some(&(frame::PART | frame::END | frame::ASK | frame::PIECE)) => FEW + 1,
            _ => 1,
        };
    }
    arrived
        .into_iter()
        .partition(|(from, message)| units[from] <= FEW || is_word(message))
}

/// A word on this machine's own hand-overs: what it may hand over next hangs on it.
pub(super) fn is_word(message: &[u8]) -> bool {
    matches!(
        message.first(),
        Some(&(frame::APPLIED | frame::LOT_APPLIED | frame::REFUSED | frame::BEYOND_STALE))
    )
}

type Frames = Vec<Vec<u8>>;

/// A turn that yields to the door leaves bulk pieces queued.
pub(super) fn owed_now(
    owed: &mut BTreeMap<MachineId, Frames>,
    peer: MachineId,
    carry: Carry,
) -> (Frames, Frames) {
    let frames = owed.remove(&peer).unwrap_or_default();
    let (interactive, pieces): (Frames, Frames) =
        frames.into_iter().partition(|frame| !is_piece(frame));
    if carry == Carry::Few && !pieces.is_empty() {
        owed.insert(peer, pieces);
        return (interactive, Vec::new());
    }
    (interactive, pieces)
}

pub(super) fn send_interactive(
    path: &mut impl Port,
    from: MachineId,
    peer: MachineId,
    part: Option<&Part>,
    owed: &[Vec<u8>],
) -> Result<(), Refusal> {
    let mut frames = part.map_or_else(Vec::new, Part::frames);
    frames.extend_from_slice(owed);
    path.send(from, peer, frames)
}

/// The accepted prefix includes pieces already in flight. A full lane leaves
/// the rest queued without refusal. A refused frame stays with that suffix.
pub(super) fn send_pieces(
    path: &mut impl Port,
    from: MachineId,
    peer: MachineId,
    pieces: &mut VecDeque<Vec<u8>>,
) -> Option<(Refusal, usize)> {
    while let Some(frame) = pieces.front() {
        if !path.bulk_outbound_fits(peer, frame.len()) {
            break;
        }
        let key = frame
            .strip_prefix(&[frame::PIECE])
            .and_then(frame::split_piece)
            .map_or_else(
                || crate::bulk_piece_key(frame),
                |(ask, _)| crate::bulk_piece_key(ask),
            );
        // Port consumes its argument even on refusal.
        if let Err(reason) = path.send_bulk_keyed(from, peer, key, frame.clone()) {
            return Some((reason, frame.len()));
        }
        pieces.pop_front();
    }
    None
}

pub(super) fn is_piece(message: &[u8]) -> bool {
    message.first() == Some(&frame::PIECE)
}

/// How far the hand-over that each machine sends in lots came. What came of it in a turn is a run of that turn, so no
/// unit is kept here for the next.
#[derive(Default)]
pub(super) struct Incoming {
    cuts: BTreeMap<MachineId, Cut>,
    /// Pending `BEYOND(at, mark)` frame awaiting the immediately following `AT(at)` or `PART(at, 0)`.
    pending_beyond: BTreeMap<MachineId, (u64, RetentionMark)>,
}

#[derive(Default)]
struct Cut {
    at: u64,
    received: usize,
    units: Vec<Vec<u8>>,
    /// When its newest unit came.
    came_at: Option<Instant>,
    /// Its end is in.
    finished: bool,
    /// The Gate took or knew a unit of it, or refused one for good.
    handled: bool,
    /// Required receiver [`RetentionMark`] when this split cut is a `Beyond` handover.
    beyond: Option<RetentionMark>,
    /// Receiver [`RetentionMark`] sampled when the first lot of this split pass started.
    /// Latched as `Some(None)` if any read fault or mid-pass eviction/replacement occurs.
    start_mark: Option<Option<RetentionMark>>,
}

impl Cut {
    fn lot(&mut self, from: MachineId) -> Run {
        Run {
            from,
            at: Some(self.at),
            units: std::mem::take(&mut self.units),
            split: true,
            beyond: self.beyond,
            start_mark: None,
        }
    }
}

impl Incoming {
    /// True while more of a hand-over is on its way: its end is not in, and something of it came a moment ago.
    pub(super) fn goes_on_now(&self) -> bool {
        let lately = |cut: &Cut| cut.came_at.is_some_and(|at| at.elapsed() < STILL_COMES);
        self.cuts.values().any(|cut| !cut.finished && lately(cut))
    }

    pub(super) fn note_beyond(&mut self, from: MachineId, at: u64, mark: RetentionMark) {
        self.pending_beyond.insert(from, (at, mark));
    }

    pub(super) fn take_beyond(&mut self, from: MachineId, at: u64) -> Option<RetentionMark> {
        let matched = self
            .pending_beyond
            .get(&from)
            .is_some_and(|(commit, _)| *commit == at);
        if matched {
            self.pending_beyond.remove(&from).map(|(_, mark)| mark)
        } else {
            self.pending_beyond.remove(&from);
            None
        }
    }

    pub(super) fn discard(&mut self, from: MachineId) {
        self.cuts.remove(&from);
    }

    pub(super) fn push(&mut self, from: MachineId, rest: &[u8]) {
        let Some((at, offset, unit)) = position(rest) else {
            self.discard(from);
            return;
        };
        if offset == 0 {
            let beyond = self.take_beyond(from, at);
            let cut = Cut {
                at,
                beyond,
                ..Cut::default()
            };
            self.cuts.insert(from, cut);
        }
        if let Some(cut) = self.cuts.get_mut(&from)
            && !cut.finished
            && (cut.at, cut.received) == (at, offset)
        {
            cut.units.push(unit.to_vec());
            cut.received += 1;
            cut.came_at = Some(Instant::now());
        } else {
            self.discard(from);
        }
    }

    pub(super) fn end(&mut self, from: MachineId, rest: &[u8]) -> Option<Run> {
        let cut = self.cuts.get_mut(&from)?;
        if !cut.finished
            && matches!(position(rest), Some((at, total, [])) if (at, total) == (cut.at, cut.received))
        {
            cut.finished = true;
            return Some(cut.lot(from));
        }
        self.discard(from);
        None
    }

    /// The lots that came of the hand-overs whose end is not in: one run a machine.
    pub(super) fn lots(&mut self) -> Vec<Run> {
        let came = self
            .cuts
            .iter_mut()
            .filter(|(_, cut)| !cut.units.is_empty());
        came.map(|(from, cut)| cut.lot(*from)).collect()
    }

    fn cut_of(&self, run: &Run) -> Option<&Cut> {
        let cut = self.cuts.get(&run.from)?;
        (run.split && run.at == Some(cut.at)).then_some(cut)
    }

    /// True when `run` goes on with a hand-over whose first lots came before it.
    pub(super) fn goes_on(&self, run: &Run) -> bool {
        self.cut_of(run)
            .is_some_and(|cut| cut.received > run.units.len())
    }

    /// Whether the Gate handled a unit of the hand-over that `run` is of by now; `handled` says it of the run alone.
    pub(super) fn handled(&mut self, run: &Run, handled: bool) -> bool {
        match self.cuts.get_mut(&run.from) {
            Some(cut) if run.split && run.at == Some(cut.at) => {
                cut.handled |= handled;
                cut.handled
            }
            _ => handled,
        }
    }

    /// The word its sender is owed for `run` once no row of its hand-over waits here. A lot is named by its end, so
    /// this speaks for every lot that came.
    #[cfg(test)]
    pub(super) fn word(&self, run: &Run) -> Option<Vec<u8>> {
        let at = run.at?;
        if run.split {
            let cut = self.cut_of(run)?;
            if !cut.finished {
                return Some(numbered(frame::LOT_APPLIED, at, cut.received, &[]));
            }
        }
        Some(frame::commit(frame::APPLIED, at))
    }

    /// Records the receiver's initial [`RetentionMark`] when the first lot of a split handover
    /// enters `take_in` (R2-01 split-pass continuity).
    pub(super) fn note_start_mark(&mut self, run: &Run, mark: Option<RetentionMark>) {
        if let Some(cut) = self.cuts.get_mut(&run.from)
            && run.split
            && run.at == Some(cut.at)
            && cut.start_mark.is_none()
        {
            cut.start_mark = Some(mark);
        }
    }

    /// Checks whether the receiver's [`RetentionMark`] remained valid and identical from the start
    /// of this handover (first lot for split passes, first entry for unsplit/waiting runs) through
    /// `mark_after`. Returns `Some(m)` only when continuity held with zero faults or evictions.
    pub(super) fn observe_mark(
        &mut self,
        run: &Run,
        mark_before: Option<RetentionMark>,
        mark_after: Option<RetentionMark>,
    ) -> Option<RetentionMark> {
        let consistent = mark_before.filter(|m| mark_after == Some(*m));
        if let Some(cut) = self.cuts.get_mut(&run.from)
            && run.split
            && run.at == Some(cut.at)
        {
            let expected = cut.start_mark.flatten();
            let still_ok = expected.filter(|m| consistent == Some(*m));
            if still_ok.is_none() {
                cut.start_mark = Some(None);
            }
            return still_ok;
        }
        consistent
    }

    /// Final or intermediate words owed to the sender (R2-04 bidirectional compatibility):
    /// - Intermediate split lot: `[LOT_APPLIED(at, received)]`
    /// - Finished with continuous retention mark `Some(mark)`: `[49-byte APPLIED(at, mark), 8-byte APPLIED(at)]`
    ///   (M3 senders consume the 49-byte frame and ignore the duplicate 8-byte ack; legacy senders
    ///   silently ignore the 49-byte frame under `frame::APPLIED` and advance on the 8-byte ack!)
    /// - Finished without verified retention mark (`None`): `[8-byte APPLIED(at)]` only.
    pub(super) fn words_retained(
        &self,
        run: &Run,
        retained: Option<RetentionMark>,
    ) -> Vec<Vec<u8>> {
        let Some(at) = run.at else {
            return Vec::new();
        };
        if run.split {
            let Some(cut) = self.cut_of(run) else {
                return Vec::new();
            };
            if !cut.finished {
                return vec![numbered(frame::LOT_APPLIED, at, cut.received, &[])];
            }
        }
        match retained {
            Some(mark) => vec![
                frame::applied_retained(at, mark),
                frame::commit(frame::APPLIED, at),
            ],
            None => vec![frame::commit(frame::APPLIED, at)],
        }
    }
}

/// Bound the receive overlay of a bulk delivery. Only the caller of this
/// function sends the lot's word, after every group and all its receipts.
/// An end that came alone brings the Gate nothing.
pub(super) fn receive(gate: &mut Gate, run: &Run, now: Times, ask: AskSender<'_>) -> ReceiveReport {
    const GROUP: usize = 2048;
    let from = run.from;
    let units = &run.units;
    if !run.split {
        return gate.receive_asking(from, units.to_vec(), now, ask);
    }
    let mut all = ReceiveReport::default();
    for group in units.chunks(GROUP) {
        let report = gate.receive_asking(from, group.to_vec(), now, ask);
        all.taken += report.taken;
        all.known += report.known;
        all.waiting += report.waiting;
        all.refused.extend(report.refused);
        all.receipts.extend(report.receipts);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::TestRunner;

    #[test]
    fn the_lots_of_a_pass_hold_every_unit_once_each_lot_within_its_bounds() {
        let mut owner = proofs_host::Vault::open(Default::default());
        let mut copy = owner.pair_a_second_machine();
        owner.give_a_full_copy(&mut copy);
        // A unit larger than most of the bounds below.
        owner.keep_record(&"long ".repeat(4_000), proofs_host::log_place());
        let peer = MachineId(copy.host().gate().machine());
        let now = owner.machine.opening().clock.now();
        let gate = owner.host().gate();
        let mut whole = gate.units_for(peer, now);
        whole.sort();
        for (most, room) in [
            (1, 1),
            (5, 1_500),
            (MAX_LOT_UNITS, 6_000),
            (MAX_LOT_UNITS, 30_000),
            (FIRST, MAX_LOT_BYTES),
        ] {
            let mut pass = Sending {
                plan: gate.outgoing(peer, now, None, None).unwrap(),
                sent: 0,
                starts: false,
                began: Instant::now(),
                flight: Flight::new(1),
                refused: false,
            };
            let mut units = Vec::new();
            while !pass.plan.finished() {
                let lot = pass.next_lot(gate, peer, now, most, room).unwrap();
                let bytes: usize = lot.iter().map(Vec::len).sum();
                assert!(lot.len() <= most && (bytes <= room || lot.len() == 1));
                units.extend(lot);
            }
            units.sort();
            assert!(units == whole, "lots of {most} units and {room} bytes");
        }
    }

    /// A turn every millisecond, with no word: when each lot leaves, and when the pass begins again.
    fn turns_without_a_word(flight: &mut Flight, from: u64) -> (Vec<u64>, u64) {
        let mut left = Vec::new();
        for now in from.. {
            if flight.is_lost(false, now) {
                return (left, now);
            }
            if flight.next_try(false) <= now {
                flight.leaves((now, 1), now);
                left.push(now);
            }
        }
        unreachable!("waits without end");
    }

    #[test]
    fn two_lots_leave_without_a_word_and_one_more_a_wait_until_the_pass_begins_again() {
        let mut flight = Flight::new(10);
        let left = turns_without_a_word(&mut flight, 100);
        assert_eq!(left, (vec![100, 101, 110, 120, 130, 140, 150], 160));
        // A word for all but the last two, and one that names no lot.
        flight.answered((130, 1), 155);
        flight.answered((130, 2), 157);
        let left = turns_without_a_word(&mut flight, 158);
        assert_eq!(left, (vec![165, 175, 185, 195, 205], 215));
        // Behind the last lot none leaves, and its word has as long.
        flight.answered((205, 1), 210);
        flight.leaves((300, 1), 300);
        assert_eq!(flight.next_try(true), 360);
        assert!(!flight.is_lost(true, 359) && flight.is_lost(true, 360));
    }

    /// Whatever the path loses, and however often the sender begins again: the Gate is given a unit only behind all
    /// those before it, no unit is kept once it was given, and the word names no more than was.
    #[test]
    fn a_lot_is_given_only_behind_those_before_it_and_its_word_names_no_more() {
        let from = MachineId::of(&[b"sender"]);
        let steps = proptest::collection::vec((0..9u8, 1..6usize, any::<bool>()), 1..80);
        let held = TestRunner::deterministic().run(&steps, |steps| {
            let nothing: &[u8] = &[];
            let mut incoming = Incoming::default();
            // Of the sender: its cut, how many units of it left, and whether the path carried each.
            let (mut cut, mut sent, mut carried) = (0u64, 0usize, true);
            // The cut the Gate was given units of last, and how many.
            let mut given = (u64::MAX, 0usize);
            for (step, count, turn_over) in steps {
                let mut last = None;
                let ends = step == 0 && sent > 0;
                match step {
                    0 if ends => {
                        last = incoming.end(from, &numbered(frame::END, cut, sent, &[])[1..]);
                        prop_assert!(last.is_some() || !carried);
                    }
                    1 => (sent, carried) = (0, true),
                    2 => (cut, sent, carried) = (cut + 1, 0, true),
                    3 => (sent, carried) = (sent + count, false),
                    _ => {
                        for _ in 0..count {
                            let unit = numbered(frame::UNIT, cut, sent, &[]);
                            incoming.push(from, &numbered(frame::PART, cut, sent, &unit)[1..]);
                            sent += 1;
                        }
                    }
                }
                if !ends && !turn_over {
                    continue;
                }
                let whole = last.is_some();
                let mut runs = incoming.lots();
                runs.extend(last);
                prop_assert!(runs.len() <= 1);
                for run in runs {
                    let at = run.at.unwrap();
                    let places: Vec<_> = run
                        .units
                        .iter()
                        .map(|unit| position(&unit[1..]).unwrap())
                        .collect();
                    let first = places.first().map_or(given.1, |place| place.1);
                    let through = first + places.len();
                    prop_assert!(first == 0 || given == (at, first));
                    let expected = (first..through).map(|index| (at, index, nothing));
                    prop_assert!(places.iter().copied().eq(expected));
                    prop_assert_eq!(incoming.goes_on(&run), first > 0);
                    given = (at, through);
                    let word = if whole {
                        frame::commit(frame::APPLIED, at)
                    } else {
                        numbered(frame::LOT_APPLIED, at, through, &[])
                    };
                    prop_assert_eq!(incoming.word(&run), Some(word));
                }
                prop_assert!(incoming.cuts.values().all(|cut| cut.units.is_empty()));
                prop_assert!(!carried || sent == 0 || given == (cut, sent));
                if ends {
                    (cut, sent, carried) = (cut + 1, 0, true);
                }
            }
            Ok(())
        });
        held.unwrap();
    }
    fn sample_judged() -> (MachineId, Times, Arc<JudgedBy>) {
        let mut owner = proofs_host::Vault::open(Default::default());
        let mut copy = owner.pair_a_second_machine();
        owner.give_a_full_copy(&mut copy);
        let peer = MachineId(copy.host().gate().machine());
        let now = owner.machine.opening().clock.now();
        let judged = owner
            .host()
            .gate()
            .outgoing(peer, now, None, None)
            .unwrap()
            .judged_by()
            .clone();
        (peer, now, judged)
    }

    #[test]
    fn r2_01_delta_never_replaces_retention_mark_and_split_eviction_clears_mark() {
        use core_base::fingerprint::{Id, Purpose};

        let p = Purpose::new("test.r2_01");
        let (peer, now, judged) = sample_judged();
        let m0 = RetentionMark {
            boot: Id::of(p, &[b"boot-a"]),
            evictions: 0,
        };
        let m1 = RetentionMark {
            boot: Id::of(p, &[b"boot-a"]),
            evictions: 1,
        };
        let wants = Id::of(p, &[b"wants-follow"]);
        let carriage = crate::Carriage::default();
        let make_part = |at: u64, kind: crate::PassKind| Part {
            at,
            began: Instant::now(),
            wants,
            by: Some(judged.clone()),
            kind,
            beyond_requires: match kind {
                crate::PassKind::Beyond(req) => Some(req),
                _ => None,
            },
            left_out: 0,
            finished: true,
            units: vec![vec![1]],
            offset: 0,
            refused: false,
        };

        // 1) Full pass establishes baseline (boot-a, 0).
        let mut h = Handed::default();
        h.note_sent(
            make_part(10, crate::PassKind::Full),
            Ack::Current,
            now,
            carriage,
        );
        assert!(h.accept_applied(10, Some(m0)));
        assert_eq!(h.applied_retained, Some(m0));
        assert!(h.applied_by.is_some());

        // 2) Ordinary Changes delta after receiver eviction reports (boot-a, 1):
        //    MUST clear applied_by/applied_retained rather than replacing m0 with m1!
        h.note_sent(
            make_part(11, crate::PassKind::Changes),
            Ack::Current,
            now,
            carriage,
        );
        assert!(h.accept_applied(11, Some(m1)));
        assert_eq!(
            h.applied_retained, None,
            "delta must never overwrite baseline with new mark"
        );
        assert!(h.applied_by.is_none());

        // 3) After loss of baseline (e.g. relink), a Changes delta MUST NOT establish a new baseline.
        h.note_sent(
            make_part(12, crate::PassKind::Changes),
            Ack::Current,
            now,
            carriage,
        );
        assert!(h.accept_applied(12, Some(m1)));
        assert_eq!(
            h.applied_retained, None,
            "delta must never create baseline without Full"
        );
        assert!(h.applied_by.is_none());

        // 4) Split pass with mid-pass eviction: receiver samples m0 on Lot 1, m1 on Final Lot ->
        //    observe_mark returns None, so receiver emits ONLY plain 8-byte APPLIED (no mark).
        let mut inc = Incoming::default();
        inc.push(peer, &numbered(frame::PART, 20, 0, b"u0")[1..]);
        let lot1 = inc.lots().pop().unwrap();
        inc.note_start_mark(&lot1, Some(m0));
        assert_eq!(inc.observe_mark(&lot1, Some(m0), Some(m0)), Some(m0));
        inc.push(peer, &numbered(frame::PART, 20, 1, b"u1")[1..]);
        let lot2 = inc
            .end(peer, &numbered(frame::END, 20, 2, &[])[1..])
            .unwrap();
        inc.note_start_mark(&lot2, Some(m1));
        assert_eq!(inc.observe_mark(&lot2, Some(m1), Some(m1)), None);
        let words = inc.words_retained(&lot2, None);
        assert_eq!(words, vec![frame::commit(frame::APPLIED, 20)]);
    }

    #[test]
    fn r2_04_bidirectional_applied_compatibility_with_legacy_peers() {
        use core_base::fingerprint::{Id, Purpose};

        let p = Purpose::new("test.r2_04");
        let (peer, now, judged) = sample_judged();
        let mark = RetentionMark {
            boot: Id::of(p, &[b"boot-compat"]),
            evictions: 3,
        };
        let run = Run {
            from: peer,
            at: Some(42),
            units: vec![b"u".to_vec()],
            split: false,
            beyond: None,
            start_mark: Some(Some(mark)),
        };
        let inc = Incoming::default();
        let words = inc.words_retained(&run, Some(mark));
        assert_eq!(words.len(), 2, "M3 emits [49-byte APPLIED, 8-byte APPLIED]");
        assert_eq!(words[0][0], frame::APPLIED);
        assert_eq!(words[1][0], frame::APPLIED);

        // Legacy sender parses only exact 8-byte APPLIED via frame::commit_of:
        // Frame 0 (49 bytes) -> None (silently ignored under frame::APPLIED); Frame 1 -> Some(42)!
        assert_eq!(frame::commit_of(&words[0][1..]), None);
        assert_eq!(frame::commit_of(&words[1][1..]), Some(42));

        // M3 sender parses Frame 0 -> Some((42, Some(mark))), then ignores duplicate Frame 1!
        let mut h = Handed::default();
        h.note_sent(
            Part {
                at: 42,
                began: Instant::now(),
                wants: Id::of(p, &[b"w"]),
                by: Some(judged),
                kind: crate::PassKind::Full,
                beyond_requires: None,
                left_out: 0,
                finished: true,
                units: vec![vec![1]],
                offset: 0,
                refused: false,
            },
            Ack::Current,
            now,
            crate::Carriage::default(),
        );
        let (c0, r0) = frame::applied_of(&words[0][1..]).unwrap();
        assert!(h.accept_applied(c0, r0));
        assert_eq!(h.applied, Some(42));
        assert_eq!(h.applied_retained, Some(mark));
        let (c1, r1) = frame::applied_of(&words[1][1..]).unwrap();
        assert!(
            !h.accept_applied(c1, r1),
            "trailing 8-byte ack must be a no-op"
        );
        assert_eq!(h.applied_retained, Some(mark));
    }

    #[test]
    fn r2_05_unfinished_empty_beyond_slice_sends_no_frames_and_consumes_no_flight() {
        use core_base::fingerprint::{Id, Purpose};

        let p = Purpose::new("test.r2_05");
        let mark = RetentionMark {
            boot: Id::of(p, &[b"boot-empty-slice"]),
            evictions: 0,
        };
        let unfinished_empty = Part {
            at: 7,
            began: Instant::now(),
            wants: Id::of(p, &[b"w"]),
            by: None,
            kind: crate::PassKind::Beyond(mark),
            beyond_requires: Some(mark),
            left_out: 0,
            finished: false,
            units: Vec::new(),
            offset: 0,
            refused: false,
        };
        assert!(!unfinished_empty.has_frames());
        assert!(!unfinished_empty.starts_lot());
        assert!(unfinished_empty.frames().is_empty());

        let finished_empty = Part {
            finished: true,
            ..unfinished_empty
        };
        assert!(finished_empty.has_frames());
        assert!(finished_empty.starts_lot());
        let frames = finished_empty.frames();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0][0], frame::BEYOND);
        assert_eq!(frames[1][0], frame::AT);
    }
}
