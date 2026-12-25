//! One serving turn carries a slice of a peer's pass. Until the last slice
//! leaves, the cursor belongs to this host alone: the path has not taken a
//! hand-over, and no applied word for it can advance the feed.
use crate::{Gate, Handed, MachineId, Pass, ReceiveReport, Run, Times, frame};
use core_base::fingerprint::Id;
use core_gate::receive::{AskSender, Outgoing};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

// Give a newly met peer a short first turn even on a modest copy. A large
// backlog then amortizes the door's connection and proof over bigger slices.
const FIRST: usize = 128;
const PER_TURN: usize = 1024;

/// The changes of a few commits: at most this many rows cross, each way, also in a turn that yields to a
/// line at the door, and also before the word for the hand-over before them. A quarter of a turn's slice:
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

pub(super) struct Sending {
    plan: Outgoing,
    sent: usize,
    began: Instant,
}

pub(super) struct Part {
    pub(super) at: u64,
    pub(super) began: Instant,
    pub(super) wants: Id,
    pub(super) left_out: usize,
    pub(super) finished: bool,
    pub(super) units: Vec<Vec<u8>>,
    offset: usize,
}

impl Handed {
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

    pub(super) fn refused(&mut self, at: u64) {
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
        self.applied_owes = (part.left_out > 0).then_some(crate::LEFT_OUT_OWES);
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

    pub(super) fn send(
        &self,
        path: &mut impl core_replica::path::Port,
        from: MachineId,
        peer: MachineId,
        part: Option<&Part>,
        owed: &[Vec<u8>],
    ) -> Result<(), core_base::register::Refusal> {
        let mut frames = part.map_or_else(Vec::new, Part::frames);
        frames.extend_from_slice(owed);
        path.send(from, peer, frames)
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
            .is_some_and(|s| s.sent > 0 && s.sent <= FIRST)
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

    fn whole(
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
        }
    }

    pub(super) fn part(
        &mut self,
        gate: &Gate,
        peer: MachineId,
        now: Times,
        serving: bool,
        few: bool,
        passes: &mut Vec<(MachineId, Pass)>,
    ) -> Option<Part> {
        if !serving {
            return Some(self.whole(gate, peer, now, passes));
        }
        let mut lot = match self.sending.take() {
            Some(lot) => lot,
            None => {
                let began = Instant::now();
                let plan = self.plan(gate, peer, now)?;
                // Few changes can widen (a list of holders brings the parts of its
                // row): then this is a large lot after all, and waits as one.
                if few && plan.pass().looked() > FEW {
                    self.slow = SLOW;
                    return None;
                }
                self.note_pass(peer, plan.pass().clone(), passes);
                Sending {
                    plan,
                    sent: 0,
                    began,
                }
            }
        };
        let limit = if lot.sent == 0 && self.applied.is_none() {
            FIRST
        } else {
            PER_TURN
        };
        // A cut invalidated between turns is dropped, not closed. Start again
        // from the last applied base, never from an unacknowledged offset.
        let units = lot.plan.next_part(gate, now, limit)?;
        let part = Part {
            at: lot.plan.commit(),
            began: lot.began,
            wants: lot.plan.wants(),
            left_out: lot.plan.left_out(),
            finished: lot.plan.finished(),
            units,
            offset: lot.sent,
        };
        if !part.finished {
            lot.sent += part.units.len();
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
            Some(&(frame::AT | frame::APPLIED | frame::REFUSED)) => 0,
            Some(&(frame::PART | frame::END | frame::ASK | frame::PIECE)) => FEW + 1,
            _ => 1,
        };
    }
    arrived.into_iter().partition(|(from, message)| {
        units[from] <= FEW || matches!(message.first(), Some(&(frame::APPLIED | frame::REFUSED)))
    })
}

/// The frames owed to `peer` that leave now. While the turn yields to the door the pieces of large bytes among
/// them stay owed.
pub(super) fn owed_now(
    owed: &mut BTreeMap<MachineId, Vec<Vec<u8>>>,
    peer: MachineId,
    carry: Carry,
) -> Vec<Vec<u8>> {
    let frames = owed.remove(&peer).unwrap_or_default();
    let (stay, leave): (Vec<_>, Vec<_>) = frames
        .into_iter()
        .partition(|message| carry == Carry::Few && is_piece(message));
    if !stay.is_empty() {
        owed.insert(peer, stay);
    }
    leave
}

pub(super) fn is_piece(message: &[u8]) -> bool {
    message.first() == Some(&frame::PIECE)
}

#[derive(Default)]
pub(super) struct Incoming(BTreeMap<MachineId, (u64, Vec<Vec<u8>>)>);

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
            self.0.insert(from, (at, Vec::new()));
        }
        if let Some((commit, units)) = self.0.get_mut(&from)
            && *commit == at
            && units.len() == offset
        {
            units.push(unit.to_vec());
        } else {
            self.discard(from);
        }
    }

    pub(super) fn end(&mut self, from: MachineId, rest: &[u8]) -> Option<Run> {
        let (commit, units) = self.0.remove(&from)?;
        let (at, total, []) = position(rest)? else {
            return None;
        };
        (at == commit && total == units.len()).then_some(Run {
            from,
            at: Some(at),
            units,
            split: true,
        })
    }
}

/// Bound the receive overlay of a bulk delivery. Only the caller of this
/// function sends the lot's word, after every group and all its receipts.
pub(super) fn receive(gate: &mut Gate, run: &Run, now: Times, ask: AskSender<'_>) -> ReceiveReport {
    const GROUP: usize = 2048;
    let from = run.from;
    let units = &run.units;
    if !run.split || units.len() <= GROUP {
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
}
