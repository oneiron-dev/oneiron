//! Session lanes belong to one Gate instance and boot. A work shares its lanes across
//! tries and nested sends only while it runs under the same starting act. A direct call
//! owns its lanes until it and all its continuations end. A run identifies reusable
//! connections, never authority. Only the Gate can carry a run across a hold or wait.
//!
//! The broker supplies the clock, binding revision and socket terms. It closes the
//! generations returned by a sweep. Reopening the Gate discards all live streams and
//! permissions to resend.

use super::Flight;
use crate::Gate;
use crate::effect::{
    IntentKey,
    duplex::{DuplexEndRecord, PendingDuplex},
    rows::Pending,
};
use crate::types::{CallId, Origin};
use core_base::fingerprint::Id;
use core_decls::grant::Holder;
use core_rows::scope::Place;
use core_rows::store::View;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(test)]
mod tests;

/// Monotonic id for each [`SessionBook`] instance, so two open Gates never share scopes or socket
/// generations even when built with the same boot id.
static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(1);

/// The run an act belongs to, as the Gate names it ([`run_of`]): what the sends of one run share
/// their lanes by. A held or waiting act keeps it in its stored origin, so a new case goes last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunScope {
    /// A live work and the act it stands started under: each try of it and each act inside one,
    /// while the work stays live under that act.
    Work { work: Id, act: Id },
    /// A call from outside any work, by its own call: its lanes end with it.
    Direct { outer: CallId },
}

/// The key of a reservation: the run, the proved actor, and the place the send is for. The Gate
/// instance and boot live on [`SessionBook`], and the broker supplies the opaque binding revision
/// beside this scope at each [`reserve`], never inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Scope {
    run: RunScope,
    actor: Holder,
    place: Place,
}

/// The terms a broker sends under: when a socket turns over, and how many lanes share it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Terms {
    /// The age in ms from which a socket takes no new call (its lifetime at the latest): its busy
    /// lanes drain, and a new socket replaces it when a send asks for one.
    pub(crate) rotate: u64,
    /// The age in ms at which a socket is retired, busy lanes and all.
    pub(crate) lifetime: u64,
    /// How many lanes one socket carries when its sends are correlated.
    pub(crate) capacity: u16,
    /// The far side tells apart the answers of several sends on one socket: up to `capacity` lanes
    /// share it. Not correlated, a socket carries one lane.
    pub(crate) correlated: bool,
}

impl Terms {
    fn hold(&self) -> bool {
        self.capacity > 0 && self.lifetime > 0
    }

    fn lanes(&self) -> usize {
        if self.correlated {
            usize::from(self.capacity)
        } else {
            1
        }
    }

    fn turn(&self) -> u64 {
        self.rotate.min(self.lifetime)
    }
}

/// One reservation: the socket by its generation, the lane on it, and the cursor of the call it
/// goes on from, when that call left it on this lane and no other call went on from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ticket {
    pub(crate) socket: u64,
    pub(crate) lane: u16,
    pub(crate) cursor: Option<Vec<u8>>,
    reservation: u64,
}

pub(crate) struct SessionBook {
    /// Unique to this open Gate instance: generations of another instance never collide.
    instance: u64,
    /// The boot the sockets below belong to: another boot retires them all.
    boot: Option<Id>,
    /// Made from the boot and instance: where the generations of its sockets start, so a ticket of
    /// another boot or Gate instance names none.
    salt: u64,
    /// How many sockets this book opened.
    opened: u64,
    /// Monotonic id for each reservation issued by this book, binding a ticket to its exact
    /// occupancy of a lane.
    reservations: u64,
    sockets: Vec<Socket>,
    /// The generations of the sockets retired since the last sweep, for the carrier to close.
    retired: Vec<u64>,
    pub(crate) named: BTreeMap<IntentKey, Pending>,
    pub(crate) duplex: BTreeMap<IntentKey, PendingDuplex>,
    // The meter calls proved_unsent synchronously. Keep the issuer's exact refusal.
    pub(crate) denied: Option<(IntentKey, core_base::register::Name)>,
    // Persisted atomically in handover when meter::named::finish calls proved_unsent.
    pub(crate) duplex_end: Option<(IntentKey, DuplexEndRecord)>,
    pub(crate) recovered: bool,
}

impl Default for SessionBook {
    fn default() -> Self {
        Self {
            instance: NEXT_INSTANCE.fetch_add(1, Ordering::Relaxed),
            boot: None,
            salt: 0,
            opened: 0,
            reservations: 0,
            sockets: Vec::new(),
            retired: Vec::new(),
            named: BTreeMap::new(),
            duplex: BTreeMap::new(),
            denied: None,
            duplex_end: None,
            recovered: false,
        }
    }
}

/// One socket of a scope and broker binding revision, under the terms it was opened with.
#[derive(Debug)]
struct Socket {
    key: Scope,
    binding_revision: Id,
    terms: Terms,
    generation: u64,
    opened_ms: u64,
    /// The latest moment seen while this socket stood open, monotonic per socket.
    seen_ms: u64,
    /// Its lanes, each opened when a call finds none free, at most as many as its terms carry
    /// ([`Terms::lanes`]). A free lane is handed again.
    lanes: Vec<Lane>,
}

/// One lane of a socket: the call that holds it now, or the call that last ended on it with the
/// cursor that call left, until another call takes the lane.
#[derive(Debug, Default)]
struct Lane {
    busy: Option<(Id, u64)>,
    left: Option<(Id, Option<Vec<u8>>)>,
}

impl Socket {
    fn age(&self) -> u64 {
        self.seen_ms.saturating_sub(self.opened_ms)
    }

    fn takes(&self) -> bool {
        self.age() < self.terms.turn()
    }

    fn spent(&self) -> bool {
        let idle = self.lanes.iter().all(|lane| lane.busy.is_none());
        self.age() >= self.terms.lifetime || (!self.takes() && idle)
    }

    fn lane_of(&self, from: &Id) -> Option<usize> {
        let ended = |lane: &Lane| matches!(&lane.left, Some((by, _)) if by == from);
        self.lanes
            .iter()
            .position(|lane| lane.busy.is_none() && ended(lane))
    }

    /// A free lane, or a new one while its terms carry one more. When `keep_cursors` is set (a
    /// continuation whose named predecessor was not found here), prefer a clean idle lane or a new
    /// lane within capacity before overwriting another call's waiting cursor.
    fn free_lane(&self, keep_cursors: bool) -> Option<usize> {
        let any_free = || self.lanes.iter().position(|lane| lane.busy.is_none());
        let more = (self.lanes.len() < self.terms.lanes()).then_some(self.lanes.len());
        if !keep_cursors {
            return any_free().or(more);
        }
        self.lanes
            .iter()
            .position(|lane| lane.busy.is_none() && !matches!(&lane.left, Some((_, Some(_)))))
            .or(more)
            .or_else(any_free)
    }

    /// `call` takes the lane `at` under `reservation`: it is handed the cursor left there when it
    /// goes on from the call that left it; another call drops it.
    fn occupy(
        &mut self,
        at: usize,
        call: Id,
        reservation: u64,
        from: Option<Id>,
    ) -> Option<Ticket> {
        let lane = u16::try_from(at).ok()?;
        if at == self.lanes.len() {
            self.lanes.push(Lane::default());
        }
        let taken = self.lanes.get_mut(at)?;
        let cursor = match taken.left.take() {
            Some((by, cursor)) if from == Some(by) => cursor,
            _ => None,
        };
        taken.busy = Some((call, reservation));
        Some(Ticket {
            socket: self.generation,
            lane,
            cursor,
            reservation,
        })
    }

    fn forget(&mut self, call: &Id) {
        for lane in &mut self.lanes {
            if matches!(&lane.left, Some((by, _)) if by == call) {
                lane.left = None;
            }
        }
    }
}

impl SessionBook {
    /// The end of the reservation `ticket`: its lane is free, and `cursor` waits on it for the one
    /// call that goes on from this one. False, and nothing changes, for a ticket the book
    /// does not hold busy: of another boot, of a socket retired or replaced since (including an old
    /// binding revision or a run that paused/stopped/completed), or one finished already.
    pub(crate) fn finish(gate: &mut Gate, ticket: &Ticket, cursor: Option<Vec<u8>>) -> bool {
        let view = gate.store.snapshot();
        let boot = gate.boot;
        gate.sessions
            .finish_at(boot, ticket, cursor, |run| runs(&view, run))
    }

    #[cfg(test)]
    pub(crate) fn retire(gate: &mut Gate, scope: &Scope) {
        let boot = gate.boot;
        gate.sessions.retire_run(boot, scope.run);
    }

    /// The generations of the sockets the carrier closes now: each socket retired since the last
    /// sweep, with those retired here, spent at the latest moment handed in or of a run that no
    /// longer runs ([`runs`], read now).
    pub(crate) fn sweep(gate: &mut Gate) -> Vec<u64> {
        let view = gate.store.snapshot();
        let boot = gate.boot;
        gate.sessions.sweep_at(boot, |run| runs(&view, run))
    }

    fn advance(&mut self, boot: Id, now_ms: u64) {
        self.align(boot);
        for socket in &mut self.sockets {
            socket.seen_ms = socket.seen_ms.max(now_ms);
        }
        self.retire_where(Socket::spent);
    }

    #[allow(clippy::too_many_arguments)]
    fn reserve_at(
        &mut self,
        boot: Id,
        scope: &Scope,
        binding_revision: Id,
        call: Id,
        now_ms: u64,
        terms: Terms,
        predecessor: Option<Id>,
    ) -> Option<Ticket> {
        self.advance(boot, now_ms);
        if !terms.hold() {
            return None;
        }
        self.retire_where(|s| s.key == *scope && s.binding_revision != binding_revision);
        let (on, at) = match self.lane_for(scope, binding_revision, terms, predecessor.as_ref()) {
            Some(found) => found,
            None => (self.open(scope, binding_revision, terms, now_ms), 0),
        };
        self.reservations += 1;
        let reservation = self.reservations;
        let ticket = self.sockets[on].occupy(at, call, reservation, predecessor);
        // No second call goes on from the predecessor: what it left elsewhere in its scope and
        // binding revision goes.
        if let Some(from) = predecessor {
            self.forget_in(scope, binding_revision, &from);
        }
        ticket
    }

    fn lane_for(
        &self,
        scope: &Scope,
        binding_revision: Id,
        terms: Terms,
        from: Option<&Id>,
    ) -> Option<(usize, usize)> {
        let fits = |s: &Socket| {
            s.key == *scope
                && s.binding_revision == binding_revision
                && s.terms == terms
                && s.takes()
        };
        let mut open = self
            .sockets
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, s)| fits(s));
        if let Some(from) = from
            && let Some(same) = open
                .clone()
                .find_map(|(on, s)| Some((on, s.lane_of(from)?)))
        {
            return Some(same);
        }
        open.find_map(|(on, s)| Some((on, s.free_lane(from.is_some())?)))
    }

    fn finish_at(
        &mut self,
        boot: Id,
        ticket: &Ticket,
        cursor: Option<Vec<u8>>,
        is_running: impl Fn(&RunScope) -> bool,
    ) -> bool {
        self.align(boot);
        self.retire_where(|s| s.spent() || !is_running(&s.key.run));
        let Some(on) = self
            .sockets
            .iter()
            .position(|s| s.generation == ticket.socket)
        else {
            return false;
        };
        let at = usize::from(ticket.lane);
        let Some((call, _)) = self.sockets[on]
            .lanes
            .get(at)
            .and_then(|lane| lane.busy)
            .filter(|(_, reservation)| *reservation == ticket.reservation)
        else {
            return false;
        };
        // Only the newest a call left is gone on from: what it left before in its scope and
        // binding revision goes.
        let key = self.sockets[on].key.clone();
        let rev = self.sockets[on].binding_revision;
        self.forget_in(&key, rev, &call);
        let lane = &mut self.sockets[on].lanes[at];
        lane.busy = None;
        lane.left = Some((call, cursor));
        self.retire_where(Socket::spent);
        true
    }

    fn retire_run(&mut self, boot: Id, run: RunScope) {
        self.align(boot);
        self.retire_where(|s| s.key.run == run);
    }

    fn sweep_at(&mut self, boot: Id, runs: impl Fn(&RunScope) -> bool) -> Vec<u64> {
        self.drain_retired(boot, |s| s.spent() || !runs(&s.key.run))
    }

    fn drain_retired(&mut self, boot: Id, retire: impl Fn(&Socket) -> bool) -> Vec<u64> {
        self.align(boot);
        self.retire_where(retire);
        let mut gone = std::mem::take(&mut self.retired);
        gone.sort_unstable();
        gone.dedup();
        gone
    }

    fn forget_in(&mut self, scope: &Scope, binding_revision: Id, call: &Id) {
        for socket in self
            .sockets
            .iter_mut()
            .filter(|s| s.key == *scope && s.binding_revision == binding_revision)
        {
            socket.forget(call);
        }
    }

    fn open(&mut self, key: &Scope, binding_revision: Id, terms: Terms, now_ms: u64) -> usize {
        let generation = self.salt.wrapping_add(self.opened);
        self.opened += 1;
        self.sockets.push(Socket {
            key: key.clone(),
            binding_revision,
            terms,
            generation,
            opened_ms: now_ms,
            seen_ms: now_ms,
            lanes: Vec::new(),
        });
        self.sockets.len() - 1
    }

    /// The book of `boot`: told another boot, it retires every socket it holds first (no ticket or
    /// cursor of the other boot goes on), and the generations it opens from here on start at this
    /// boot's and instance's salt.
    fn align(&mut self, boot: Id) {
        if self.boot != Some(boot) {
            self.retire_where(|_| true);
            self.boot = Some(boot);
            self.salt = salt_of(&boot, self.instance);
        }
    }

    fn retire_where(&mut self, gone: impl Fn(&Socket) -> bool) {
        self.sockets.retain(|socket| {
            let retire = gone(socket);
            if retire {
                self.retired.push(socket.generation);
            }
            !retire
        });
    }
}

/// Where the generations of the sockets of `boot` and `instance` start: a SplitMix64 mix of the
/// boot's first eight bytes and the Gate instance id.
fn salt_of(boot: &Id, instance: u64) -> u64 {
    let [a, b, c, d, e, f, g, h, ..] = *boot.as_bytes();
    let mut x =
        u64::from_be_bytes([a, b, c, d, e, f, g, h]) ^ instance.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// The scope of a send that the act `flight` makes for `place`: the act's run ([`run_of`]), its
/// proved actor and `place`. `None` for an act of no run: its sends share no lane.
#[cfg(test)]
fn scope(gate: &Gate, flight: &Flight, place: Place) -> Option<Scope> {
    let run = run_of(gate, flight)?;
    Some(Scope {
        run,
        actor: flight.actor.holder(),
        place,
    })
}

/// Prefer the predecessor's lane, then the youngest compatible socket with capacity.
/// Only one continuation can take a cursor, under the original binding and scope.
pub(crate) fn reserve(
    gate: &mut Gate,
    scope: &Scope,
    binding_revision: Id,
    call_id: Id,
    now_ms: u64,
    terms: Terms,
    predecessor: Option<Id>,
) -> Option<Ticket> {
    let boot = gate.boot;
    if !runs(&gate.store.snapshot(), &scope.run) {
        gate.sessions.advance(boot, now_ms);
        gate.sessions.retire_run(boot, scope.run);
        return None;
    }
    gate.sessions.reserve_at(
        boot,
        scope,
        binding_revision,
        call_id,
        now_ms,
        terms,
        predecessor,
    )
}

/// The run of the act `f`, named at the Gate: for a try of a pack's work or a job's firing, the
/// run of that work while it runs ([`runs`]); for any other act (including a nested act carrying
/// `FromOuter::scope`), the run it names ([`named`]) while that run still runs.
pub(crate) fn run_of(gate: &Gate, f: &Flight) -> Option<RunScope> {
    let view = gate.store.snapshot();
    let run = match &f.origin {
        Origin::Work { work, .. } | Origin::Job { work, .. } => live(&view, *work),
        _ => named(f),
    };
    run.filter(|run| runs(&view, run))
}

/// The run `f` names before the vault is read. A call from outside made now names itself; an act a
/// body called, or one that goes on after a hold or a wait, names the run the Gate handed it
/// (`FromOuter::scope`), which no row written before holds. A try's own act and a job's name none
/// here: their origin names the work itself, read in [`run_of`].
pub(crate) fn named(f: &Flight) -> Option<RunScope> {
    match &f.origin {
        Origin::Work { .. } | Origin::Job { .. } => None,
        Origin::Host if !f.went_on_before() => Some(RunScope::Direct { outer: f.call }),
        _ => f.from_outer.scope,
    }
}

/// The run a held or waiting act keeps in its frozen origin (`FrozenOrigin::scoped`): its run
/// ([`run_of`]), which a resumed act names no more by its work (a wait freezes a try's own act as
/// the host's). A job's firing keeps none: its frozen origin names its work itself
/// (`FrozenOrigin::Job`, which the tick reads as it is), and its run is read from that work again
/// when it goes on.
pub(crate) fn kept(gate: &Gate, f: &Flight) -> Option<RunScope> {
    match &f.origin {
        Origin::Job { .. } => None,
        _ => run_of(gate, f),
    }
}

/// The run of a call from outside any work that `f` begins at the top (no call inside a call): it
/// ends with it.
pub(crate) fn direct_run(gate: &Gate, f: &Flight) -> Option<RunScope> {
    named(f).filter(|run| gate.nested == 0 && matches!(run, RunScope::Direct { .. }))
}

/// The end of a call from outside any work ([`direct_run`]): every lane of its run is retired once
/// the call is neither held/waiting nor waited on by an outer waiting act to run again.
pub(crate) fn retire_direct(
    gate: &mut Gate,
    run: Option<RunScope>,
    call: CallId,
    answer: &crate::types::CallAnswer,
) {
    let Some(run) = run else { return };
    let view = gate.store.snapshot();
    let held = crate::judge::held_of(call);
    let open = matches!(answer, crate::types::CallAnswer::Held { .. })
        || super::read_held(&view, &held).is_some()
        || super::read_waiting(&view, &held).is_some();
    if !open {
        let boot = gate.boot;
        gate.sessions.retire_run(boot, run);
        crate::effect::duplex::close_retired_on_ports(gate);
    }
}

/// A held act of a direct call that was dropped without resuming retires its run's lanes once no
/// outer waiting act still waits on it.
pub(crate) fn retire_dropped_direct(gate: &mut Gate, origin: &super::FrozenOrigin, call: CallId) {
    let Some(run @ RunScope::Direct { .. }) = origin.scope() else {
        return;
    };
    let waited =
        super::read_waiting(&gate.store.snapshot(), &crate::judge::held_of(call)).is_some();
    if !waited {
        let boot = gate.boot;
        gate.sessions.retire_run(boot, run);
        crate::effect::duplex::close_retired_on_ports(gate);
    }
}

/// The run of a live work: the work and the act it stands started under. `None` for work with no
/// row here, or with an outcome (done, failed, given up, cancelled).
fn live(view: &dyn View, work: Id) -> Option<RunScope> {
    let row = core_run::read_work(view, core_run::WorkId(work))?;
    row.outcome().is_none().then(|| RunScope::Work {
        work,
        act: row.started_under().act,
    })
}

/// A run named before still stands: its work is live under the act it was named with; a call from
/// outside always.
fn stands(view: &dyn View, run: &RunScope) -> bool {
    match run {
        RunScope::Work { work, .. } => live(view, *work) == Some(*run),
        RunScope::Direct { .. } => true,
    }
}

/// The run goes on: a call from outside any work until its end retires it; a work while it stands
/// live under the same act and its open try is neither parked (a pause, a hold, a wait) nor asked
/// to stop.
fn runs(view: &dyn View, run: &RunScope) -> bool {
    let RunScope::Work { work, .. } = run else {
        return true;
    };
    let open = core_run::open_try_of(view, core_run::WorkId(*work)).map(|tr| tr.state());
    let halted = matches!(
        open,
        Some(core_run::TryState::Parked | core_run::TryState::Stopping)
    );
    stands(view, run) && !halted
}

/// Reconstructs the session [`Scope`] of a waiting act from its frozen origin, actor, and place,
/// returning `None` if its run no longer stands or has been paused/stopped.
pub(crate) fn scope_of_waiting(gate: &Gate, wait: &crate::call::WaitingAct) -> Option<Scope> {
    let view = gate.store.snapshot();
    let run = match wait.origin.scope() {
        Some(run) => Some(run),
        None => match wait.origin.thaw() {
            Origin::Work { work, .. } | Origin::Job { work, .. } => live(&view, work),
            _ => None,
        },
    }
    .filter(|run| runs(&view, run))?;
    Some(Scope {
        run,
        actor: wait.actor.thaw().holder(),
        place: wait.at,
    })
}

/// Advances the book's clock to `now_ms`, retires spent/stopped sockets, and returns all retired
/// socket generations for the host carrier to close.
pub(crate) fn advance_and_sweep(gate: &mut Gate, now_ms: u64) -> Vec<u64> {
    let view = gate.store.snapshot();
    let boot = gate.boot;
    gate.sessions.advance(boot, now_ms);
    gate.sessions.sweep_at(boot, |run| runs(&view, run))
}

/// Immediately retires one socket generation (e.g. after disconnect, error, or abort).
pub(crate) fn retire_generation(gate: &mut Gate, generation: u64) -> Vec<u64> {
    gate.sessions
        .drain_retired(gate.boot, |s| s.generation == generation)
}

/// Retires every socket of `scope` (same run, actor, and place) without touching other scopes.
pub(crate) fn retire_scope(gate: &mut Gate, scope: &Scope) -> Vec<u64> {
    gate.sessions.drain_retired(gate.boot, |s| s.key == *scope)
}

/// Retires every open socket generation on Gate shutdown.
pub(crate) fn retire_all(gate: &mut Gate) -> Vec<u64> {
    gate.sessions.drain_retired(gate.boot, |_| true)
}

/// True while `generation` is still held open in this Gate's `SessionBook`.
pub(crate) fn holds_generation(gate: &Gate, generation: u64) -> bool {
    gate.sessions.boot == Some(gate.boot)
        && gate
            .sessions
            .sockets
            .iter()
            .any(|s| s.generation == generation)
}

/// Releases an aborted lane on a correlated socket without leaving a cursor (so sibling calls on
/// that socket continue undisturbed).
pub(crate) fn release_aborted_lane(gate: &mut Gate, ticket: &Ticket) {
    let boot = gate.boot;
    gate.sessions.align(boot);
    let Some(on) = gate
        .sessions
        .sockets
        .iter()
        .position(|s| s.generation == ticket.socket)
    else {
        return;
    };
    let at = usize::from(ticket.lane);
    if let Some(lane) = gate.sessions.sockets[on].lanes.get_mut(at)
        && lane
            .busy
            .is_some_and(|(_, reservation)| reservation == ticket.reservation)
    {
        lane.busy = None;
        lane.left = None;
    }
    gate.sessions.retire_where(Socket::spent);
}

pub(crate) fn pending_retired(gate: &Gate) -> &[u64] {
    &gate.sessions.retired
}

pub(crate) fn sweep(gate: &mut Gate) -> Vec<u64> {
    SessionBook::sweep(gate)
}

pub(crate) fn finish(gate: &mut Gate, ticket: &Ticket, cursor: Option<Vec<u8>>) -> bool {
    SessionBook::finish(gate, ticket, cursor)
}
