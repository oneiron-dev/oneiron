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
use core_gate::receive::{AskSender, Outgoing};
use core_replica::path::Port;
use std::collections::{BTreeMap, VecDeque};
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
            let before = self.plan.cursor();
            let more = self.plan.next_lot(gate, now, most - units.len(), room)?;
            let bytes: usize = more.iter().map(Vec::len).sum();
            if bytes > room && !units.is_empty() {
                // The first unit of a look is given whatever its size. This one begins the next lot: it is looked
                // up again there and not kept till then, because its row may be erased meanwhile.
                self.plan = gate.outgoing_from_cursor(peer, now, before?).ok()?;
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
        self.flying.insert(end.at, (Some(end.wants), end.owes()));
        while self.flying.len() > crate::FLYING_KEPT {
            self.flying.pop_first();
        }
    }

    /// Only a word for a finished send can advance the base. In particular,
    /// an answer arriving during a retry makes the rest of that retry moot.
    pub(super) fn accept_applied(&mut self, at: u64) -> bool {
        if self.applied >= Some(at) {
            return false;
        }
        let Some(&(wants, owes)) = self.flying.get(&at) else {
            return false;
        };
        (self.applied, self.applied_wants, self.applied_owes) = (Some(at), wants, owes);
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
        if let Some((_, owes)) = self.flying.get_mut(&at) {
            *owes = Some(crate::REFUSED_OWES);
        } else if self.applied == Some(at) {
            self.applied_owes = Some(crate::REFUSED_OWES);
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
            .is_some_and(|s| s.sent > 0 && s.sent <= FIRST && s.next_try() == 0)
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
        let start = self
            .announcing(gate.seq())
            .then_some(|at| self.start(peer, at));
        gate.outgoing_with_start(peer, now, base, owes, start).ok()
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
        self.note_pass(peer, all.pass, passes);
        Part {
            at: gate.seq(),
            began,
            wants: all.wants,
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
                began,
                refused: false,
                ..lot
            });
            return None;
        };
        let part = Part {
            at: lot.plan.commit(),
            began: lot.began,
            wants: lot.plan.wants(),
            left_out: lot.plan.left_out(),
            finished: lot.plan.finished(),
            units,
            offset: lot.sent,
            refused: lot.refused,
        };
        // A pass that left in one slice is a hand-over like any other: its word is waited for in `Handed::sent`.
        if !part.finished || part.offset > 0 {
            lot.sent += part.units.len();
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
        self.finished && self.offset == 0 && self.units.is_empty()
    }

    pub(super) fn starts_lot(&self) -> bool {
        self.offset == 0 && !self.units.is_empty()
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
        !self.units.is_empty() || (self.offset > 0 && self.finished)
    }

    fn frames(&self) -> Vec<Vec<u8>> {
        if self.offset == 0 {
            if self.units.is_empty() {
                return Vec::new();
            }
            if self.finished {
                return std::iter::once(frame::commit(frame::AT, self.at))
                    .chain(self.units.iter().map(|unit| frame::of(frame::UNIT, unit)))
                    .collect();
            }
        }
        let mut frames: Vec<_> = self
            .units
            .iter()
            .enumerate()
            .map(|(i, unit)| numbered(frame::PART, self.at, self.offset + i, unit))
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
            Some(&frame::AT) => 0,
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
        Some(&(frame::APPLIED | frame::LOT_APPLIED | frame::REFUSED))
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
pub(super) struct Incoming(BTreeMap<MachineId, Cut>);

#[derive(Default)]
struct Cut {
    at: u64,
    received: usize,
    units: Vec<Vec<u8>>,
    /// Its end is in.
    finished: bool,
    /// The Gate took or knew a unit of it, or refused one for good.
    handled: bool,
}

impl Cut {
    fn lot(&mut self, from: MachineId) -> Run {
        Run {
            from,
            at: Some(self.at),
            units: std::mem::take(&mut self.units),
            split: true,
        }
    }
}

impl Incoming {
    pub(super) fn discard(&mut self, from: MachineId) {
        self.0.remove(&from);
    }

    pub(super) fn push(&mut self, from: MachineId, rest: &[u8]) {
        let Some((at, offset, unit)) = position(rest) else {
            self.discard(from);
            return;
        };
        if offset == 0 {
            let cut = Cut {
                at,
                ..Cut::default()
            };
            self.0.insert(from, cut);
        }
        if let Some(cut) = self.0.get_mut(&from)
            && !cut.finished
            && (cut.at, cut.received) == (at, offset)
        {
            cut.units.push(unit.to_vec());
            cut.received += 1;
        } else {
            self.discard(from);
        }
    }

    pub(super) fn end(&mut self, from: MachineId, rest: &[u8]) -> Option<Run> {
        let cut = self.0.get_mut(&from)?;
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
        let came = self.0.iter_mut().filter(|(_, cut)| !cut.units.is_empty());
        came.map(|(from, cut)| cut.lot(*from)).collect()
    }

    fn cut_of(&self, run: &Run) -> Option<&Cut> {
        let cut = self.0.get(&run.from)?;
        (run.split && run.at == Some(cut.at)).then_some(cut)
    }

    /// True when `run` goes on with a hand-over whose first lots came before it.
    pub(super) fn goes_on(&self, run: &Run) -> bool {
        self.cut_of(run)
            .is_some_and(|cut| cut.received > run.units.len())
    }

    /// Whether the Gate handled a unit of the hand-over that `run` is of by now; `handled` says it of the run alone.
    pub(super) fn handled(&mut self, run: &Run, handled: bool) -> bool {
        match self.0.get_mut(&run.from) {
            Some(cut) if run.split && run.at == Some(cut.at) => {
                cut.handled |= handled;
                cut.handled
            }
            _ => handled,
        }
    }

    /// The word its sender is owed for `run` once no row of its hand-over waits here. A lot is named by its end, so
    /// this speaks for every lot that came.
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
    use core_base::fingerprint::Purpose;
    use proptest::prelude::*;
    use proptest::test_runner::TestRunner;

    #[test]
    fn a_gap_or_a_wrong_end_never_delivers_a_prefix() {
        let from = MachineId(Id::of(Purpose::new("test.host.parts"), &[]));
        let mut incoming = Incoming::default();
        let first = numbered(frame::PART, 4, 0, b"first");
        let second = numbered(frame::PART, 4, 1, b"second");
        let end = numbered(frame::END, 4, 2, &[]);
        incoming.push(from, &first[1..]);
        assert!(incoming.end(from, &end[1..]).is_none());
        incoming.push(from, &first[1..]);
        incoming.push(from, &numbered(frame::PART, 4, 2, b"gap")[1..]);
        assert!(incoming.end(from, &end[1..]).is_none());
        incoming.push(from, &first[1..]);
        incoming.push(from, &second[1..]);
        assert!(
            incoming
                .end(from, &numbered(frame::END, 5, 2, &[])[1..])
                .is_none()
        );
        incoming.push(from, &first[1..]);
        incoming.push(from, &second[1..]);
        let run = incoming.end(from, &end[1..]).unwrap();
        assert_eq!(
            (run.from, run.at, run.units),
            (from, Some(4), vec![b"first".to_vec(), b"second".to_vec()])
        );
        assert!(incoming.end(from, &end[1..]).is_none());
    }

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
                prop_assert!(incoming.0.values().all(|cut| cut.units.is_empty()));
                prop_assert!(!carried || sent == 0 || given == (cut, sent));
                if ends {
                    (cut, sent, carried) = (cut + 1, 0, true);
                }
            }
            Ok(())
        });
        held.unwrap();
    }
}
