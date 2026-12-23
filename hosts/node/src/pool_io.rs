//! Native pool worker supervision (`recover`) and bounded, hash-checked file return
//! (`return_files`) over injected runtime, byte, and storage ports.

use std::collections::BTreeSet;
use std::fmt;

/// Supervision timeouts, recovery budgets, and small-file threshold for pool I/O.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub direct_reattach: u32,
    pub held_recoveries: u32,
    pub heartbeat_silence_s: u64,
    pub readiness_s: u64,
    pub replacement_s: u64,
    pub small_bytes: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            direct_reattach: 3,
            held_recoveries: 4,
            heartbeat_silence_s: 300,
            readiness_s: 180,
            replacement_s: 300,
            small_bytes: 1 << 20,
        }
    }
}

/// How a booking attaches to its pool worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Direct,
    Held,
}

/// Hardware class required by a booking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Gpu,
    CpuOnly,
}

/// Observed liveness of the worker's lease card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Card {
    Present,
    #[default]
    Uncertain,
    Gone,
}

/// Snapshot returned by [`Runtime::status`] for one supervision poll.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub card: Card,
    pub ready: bool,
    pub gpu: bool,
    pub stream: bool,
    pub heartbeat: Option<u64>,
    pub end: Option<i32>,
}

/// Opaque error returned by an injected pool I/O port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortError;

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("pool I/O port error")
    }
}

impl std::error::Error for PortError {}

/// Injected worker control port driven by [`recover`].
pub trait Runtime {
    fn status(&mut self, booking: &str) -> Status;
    fn start(&mut self, booking: &str) -> Result<(), PortError>;
    fn attach(&mut self, booking: &str, out: u64, err: u64) -> Result<(), PortError>;
    fn replace_dispatcher(&mut self, booking: &str) -> Result<(), PortError>;
}

/// Outcome of one [`recover`] supervision turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Waiting,
    Requeue,
    NoGpu,
    Running,
    Ended(i32),
    RunnerError,
    Lost,
}

/// Terminal outcomes only: makes settling into a non-terminal turn unrepresentable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettledTurn {
    Requeue,
    NoGpu,
    Ended(i32),
    RunnerError,
    Lost,
}

impl SettledTurn {
    fn into_turn(self) -> Turn {
        match self {
            Self::Requeue => Turn::Requeue,
            Self::NoGpu => Turn::NoGpu,
            Self::Ended(code) => Turn::Ended(code),
            Self::RunnerError => Turn::RunnerError,
            Self::Lost => Turn::Lost,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ActiveState {
    started_at: u64,
    last_beat: u64,
    recoveries: u32,
    usage_s: u64,
}

/// Lifecycle phase of a booking.
///
/// Encoding the phase as an enum makes it impossible for a booking to start twice, accumulate
/// usage before starting, or perform runtime effects after settling.
#[derive(Clone, Copy, Debug)]
enum Phase {
    Pending,
    Active(ActiveState),
    Settled { turn: SettledTurn, usage_s: u64 },
}

/// Supervision state for one pool worker booking.
#[derive(Clone, Debug)]
pub struct Booking {
    id: String,
    mode: Mode,
    device: Device,
    assigned_at: u64,
    out: u64,
    err: u64,
    phase: Phase,
}

impl Booking {
    pub fn new(id: &str, mode: Mode, device: Device, assigned_at: u64) -> Booking {
        Booking {
            id: id.to_owned(),
            mode,
            device,
            assigned_at,
            out: 0,
            err: 0,
            phase: Phase::Pending,
        }
    }

    /// A booking whose start was written down before this process had it in hand: it is watched, and never started
    /// again. What it used counts from `started_at`. The silence of its runner counts from `resumed_at`, when this
    /// process took it up: whatever the runner said before, it did not say to this one.
    pub fn resumed(
        id: &str,
        mode: Mode,
        device: Device,
        started_at: u64,
        resumed_at: u64,
    ) -> Booking {
        let state = ActiveState {
            started_at,
            last_beat: resumed_at,
            recoveries: 0,
            usage_s: 0,
        };
        Booking {
            phase: Phase::Active(state),
            ..Booking::new(id, mode, device, started_at)
        }
    }

    /// Advances independent stdout and stderr stream byte offsets monotonically.
    pub fn received(&mut self, out: u64, err: u64) {
        self.out = self.out.max(out);
        self.err = self.err.max(err);
    }

    /// Elapsed runtime seconds observed since start (zero before start; frozen once settled).
    pub fn usage_s(&self) -> u64 {
        match self.phase {
            Phase::Pending => 0,
            Phase::Active(state) => state.usage_s,
            Phase::Settled { usage_s, .. } => usage_s,
        }
    }

    fn settle(&mut self, turn: SettledTurn, usage_s: u64) -> Turn {
        self.phase = Phase::Settled { turn, usage_s };
        turn.into_turn()
    }
}

/// Advances one supervision turn for `booking` against `runtime` at timestamp `now`.
pub fn recover<R: Runtime + ?Sized>(
    booking: &mut Booking,
    settings: &Settings,
    now: u64,
    runtime: &mut R,
) -> Turn {
    match booking.phase {
        Phase::Settled { turn, .. } => turn.into_turn(),
        Phase::Pending => recover_pending(booking, settings, now, runtime),
        Phase::Active(state) => recover_active(booking, state, settings, now, runtime),
    }
}

fn recover_pending<R: Runtime + ?Sized>(
    booking: &mut Booking,
    settings: &Settings,
    now: u64,
    runtime: &mut R,
) -> Turn {
    let seen = runtime.status(&booking.id);
    if !seen.ready {
        if now.saturating_sub(booking.assigned_at) > settings.readiness_s {
            return booking.settle(SettledTurn::Requeue, 0);
        }
        return Turn::Waiting;
    }
    if booking.device == Device::Gpu && !seen.gpu {
        return booking.settle(SettledTurn::NoGpu, 0);
    }
    booking.phase = Phase::Active(ActiveState {
        started_at: now,
        last_beat: now,
        recoveries: 0,
        usage_s: 0,
    });
    let _ = runtime.start(&booking.id);
    Turn::Running
}

fn recover_active<R: Runtime + ?Sized>(
    booking: &mut Booking,
    mut state: ActiveState,
    settings: &Settings,
    now: u64,
    runtime: &mut R,
) -> Turn {
    let seen = runtime.status(&booking.id);
    state.usage_s = now.saturating_sub(state.started_at);
    if let Some(beat) = seen.heartbeat {
        state.last_beat = state.last_beat.max(beat);
    }
    if let Some(code) = seen.end {
        let turn = booking.settle(SettledTurn::Ended(code), state.usage_s);
        if booking.mode == Mode::Held {
            let _ = runtime.replace_dispatcher(&booking.id);
        }
        return turn;
    }
    if now.saturating_sub(state.last_beat) > settings.heartbeat_silence_s {
        return booking.settle(SettledTurn::RunnerError, state.usage_s);
    }
    if seen.stream {
        booking.phase = Phase::Active(state);
        return Turn::Running;
    }
    recover_broken_stream(booking, state, seen.card, settings, runtime)
}

fn recover_broken_stream<R: Runtime + ?Sized>(
    booking: &mut Booking,
    mut state: ActiveState,
    card: Card,
    settings: &Settings,
    runtime: &mut R,
) -> Turn {
    if card == Card::Gone {
        return booking.settle(SettledTurn::Lost, state.usage_s);
    }
    let budget = match booking.mode {
        Mode::Direct => settings.direct_reattach,
        Mode::Held => settings.held_recoveries,
    };
    if state.recoveries >= budget {
        return booking.settle(SettledTurn::RunnerError, state.usage_s);
    }
    state.recoveries += 1;
    booking.phase = Phase::Active(state);
    let _ = runtime.attach(&booking.id, booking.out, booking.err);
    Turn::Running
}

/// One archive member offered for return from a worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub part: String,
    pub name: String,
    pub len: u64,
    pub hash: [u8; 32],
    pub link: Option<String>,
}

/// Injected byte reader for worker output parts.
pub trait Bytes {
    fn read(&mut self, part: &str) -> Result<Vec<u8>, PortError>;
}

/// Available quota and free space at a return destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub quota: u64,
    pub free: u64,
}

/// Injected destination storage port for [`return_files`].
pub trait Storage {
    fn room(&self, to: &str) -> Room;
    fn write(&mut self, to: &str, name: &str, bytes: &[u8]) -> Result<(), PortError>;
}

/// Summary of a bounded file return.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub home: u64,
    pub retained: Vec<(String, u64)>,
    pub complete: bool,
}

/// Validation refusal preventing any destination writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Name(String),
    Link(String),
    Length(String),
    Hash(String),
}

/// Member whose name, link absence, exact length, and BLAKE3 digest have all been verified.
struct VerifiedWrite<'a> {
    member: &'a Member,
    data: Vec<u8>,
}

/// Validates, prioritizes small-first, hash-checks, and writes bounded worker outputs to `to`.
pub fn return_files<B: Bytes + ?Sized, S: Storage + ?Sized>(
    to: &str,
    members: &[Member],
    settings: &Settings,
    bytes: &mut B,
    storage: &mut S,
) -> Result<Receipt, Refusal> {
    validate_members(members)?;
    let room = storage.room(to);
    let left = room.quota.min(room.free);
    let (queued, mut retained) = stage_members(members, settings.small_bytes, left, bytes)?;
    let home = write_staged(to, &queued, storage, &mut retained);
    let complete = retained.is_empty();
    Ok(Receipt {
        home,
        retained,
        complete,
    })
}

fn validate_members(members: &[Member]) -> Result<(), Refusal> {
    let mut seen = BTreeSet::new();
    for member in members {
        if member.link.is_some() {
            return Err(Refusal::Link(member.name.clone()));
        }
        if !is_safe_name(&member.name) || !seen.insert(member.name.as_str()) {
            return Err(Refusal::Name(member.name.clone()));
        }
    }
    Ok(())
}

fn is_safe_name(name: &str) -> bool {
    if name.is_empty() || name.starts_with('/') || name.contains('\\') || name.contains('\0') {
        return false;
    }
    name.split('/')
        .all(|seg| !seg.is_empty() && seg != "." && seg != ".." && seg.len() <= 255)
}

fn stage_members<'a, B: Bytes + ?Sized>(
    members: &'a [Member],
    small_bytes: u64,
    mut left: u64,
    bytes: &mut B,
) -> Result<(Vec<VerifiedWrite<'a>>, Vec<(String, u64)>), Refusal> {
    let ordered = members
        .iter()
        .filter(|member| member.len <= small_bytes)
        .chain(members.iter().filter(|member| member.len > small_bytes));
    let mut queued = Vec::new();
    let mut retained = Vec::new();
    for member in ordered {
        if member.len > left {
            retained.push((member.part.clone(), member.len));
            continue;
        }
        let Ok(data) = bytes.read(&member.part) else {
            retained.push((member.part.clone(), member.len));
            continue;
        };
        if data.len() as u64 != member.len {
            return Err(Refusal::Length(member.name.clone()));
        }
        if core_base::fingerprint::file_hash(&data) != member.hash {
            return Err(Refusal::Hash(member.name.clone()));
        }
        left -= member.len;
        queued.push(VerifiedWrite { member, data });
    }
    Ok((queued, retained))
}

fn write_staged<S: Storage + ?Sized>(
    to: &str,
    queued: &[VerifiedWrite<'_>],
    storage: &mut S,
    retained: &mut Vec<(String, u64)>,
) -> u64 {
    let mut home = 0u64;
    for item in queued {
        match storage.write(to, &item.member.name, &item.data) {
            Ok(()) => home = home.saturating_add(item.member.len),
            Err(PortError) => retained.push((item.member.part.clone(), item.member.len)),
        }
    }
    home
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A worker that shows this and does nothing it is asked.
    struct Shown(Status);

    impl Runtime for Shown {
        fn status(&mut self, _booking: &str) -> Status {
            self.0
        }
        fn start(&mut self, _booking: &str) -> Result<(), PortError> {
            panic!("a job that was started before is not started again")
        }
        fn attach(&mut self, _booking: &str, _out: u64, _err: u64) -> Result<(), PortError> {
            Err(PortError)
        }
        fn replace_dispatcher(&mut self, _booking: &str) -> Result<(), PortError> {
            Err(PortError)
        }
    }

    /// An old job whose worker does not answer the first question of the process that took it up runs on. A runner is
    /// given up once it has said nothing to that process for the whole bound, and the job's use counts from its start.
    #[test]
    fn a_resumed_job_is_silent_only_since_it_was_taken_up() {
        let settings = Settings::default();
        let (started, resumed) = (1_000, 5_000);
        let mut booking = Booking::resumed("b", Mode::Direct, Device::Gpu, started, resumed);
        let unreachable = Status::default();
        let mute = Status {
            stream: true,
            ..Status::default()
        };
        let last = resumed + settings.heartbeat_silence_s;
        for (now, status, turn) in [
            (resumed, unreachable, Turn::Running),
            (last, mute, Turn::Running),
            (last + 1, mute, Turn::RunnerError),
        ] {
            let answer = recover(&mut booking, &settings, now, &mut Shown(status));
            assert_eq!((answer, booking.usage_s()), (turn, now - started), "{now}");
        }
    }
}
