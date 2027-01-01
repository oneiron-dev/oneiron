//! What is left behind at a provider and costs: when a lease is ended and why, when a volume is deleted by itself, and
//! how much storage one cap lets in.

use crate::forms::rent::{ExecState, RentState, VolumeObs};
use crate::forms::seen::Blocked;
use crate::forms::{
    AccountRow, ComputeSpec, DomainStatus, ExecRow, FundingPolicyRow, MountMode, OfAccount,
    VolumeMount, VolumePhase, VolumeUsageRow,
};
use crate::names::words;
use crate::spec::{blocked, short};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;

/// No storage domain ever holds as much: a tebibyte of 2^40 bytes, which the sum stays below.
pub const STORAGE_BOUND: u64 = 1 << 40;

/// The latest moment the end of a lease may be asked for, so that it is gone in time.
pub fn latest_end(stop_by: Moment, policy: &FundingPolicyRow) -> Moment {
    let lead = policy.teardown_ms_max.saturating_add(policy.skew_ms);
    Moment(stop_by.0.saturating_sub(lead))
}

/// When a lease is ended by itself: its time is nearly over, or nobody used it for as long as the policy allows.
pub fn ends_at(stop_by: Moment, last_used: Moment, policy: &FundingPolicyRow) -> Moment {
    let idle = Moment(last_used.0.saturating_add(policy.max_idle_ms));
    latest_end(stop_by, policy).min(idle)
}

/// Nothing more happens to the command.
pub fn is_over(state: ExecState) -> bool {
    use ExecState as E;
    matches!(state, E::Exited | E::TimedOut | E::Refused)
}

/// The last use of a box: by the one it is for, or by a command that may still run in it. What only looks at a box
/// does not use it.
pub fn last_use<'a>(last_used: Moment, commands: impl IntoIterator<Item = &'a ExecRow>) -> Moment {
    let running = commands.into_iter().filter(|one| !is_over(one.state));
    running.fold(last_used, |last, one| last.max(one.until))
}

/// What speaks for the end of one lease.
#[derive(Clone, Debug)]
pub struct Guarded<'a> {
    pub stop_by: Moment,
    /// As [`last_use`] finds it.
    pub last_use: Moment,
    pub state: &'a RentState,
    /// It is being ended already, for this.
    pub ending: Option<&'a Name>,
    /// Its order was taken back.
    pub cancel: Option<&'a Name>,
    /// Until when the word that nobody needs it can be taken back, where it was said.
    pub done: Option<Moment>,
    /// Its hold was given back, and it stands.
    pub unpaid: bool,
    /// Of the balance it draws on.
    pub status: DomainStatus,
}

/// When the guard of the lease has to look at it next: the earliest of everything that ends it.
pub fn looks_at(it: &Guarded<'_>, policy: &FundingPolicyRow) -> Moment {
    let ends = ends_at(it.stop_by, it.last_use, policy);
    it.done.map_or(ends, |done| done.min(ends))
}

/// Why the lease ends now; `None`: it goes on until [`looks_at`].
pub fn why_end(it: &Guarded<'_>, policy: &FundingPolicyRow, now: Moment) -> Option<Name> {
    if let Some(why) = it.ending.or(it.cancel) {
        return Some(why.clone());
    }
    // A stopped box still bills for its disk, and nobody keeps one warm.
    let idle = matches!(
        it.state,
        RentState::Stopped { .. } | RentState::TakenAway { .. }
    ) || it.last_use.0.saturating_add(policy.max_idle_ms) <= now.0;
    let reasons = [
        (it.done.is_some_and(|at| at <= now), words::DONE),
        (it.unpaid, words::EXCESS),
        (it.status == DomainStatus::EndAll, words::END_ALL),
        (latest_end(it.stop_by, policy) <= now, words::EXPIRED),
        (idle, words::IDLE),
    ];
    let mut hold = reasons.into_iter().filter(|(holds, _)| *holds);
    hold.next().map(|(_, word)| word)
}

// ---- Volumes ----

/// The most a volume was seen at, or is held to by its provider.
pub fn peak(seen: &VolumeObs, before: u64) -> u64 {
    before.max(seen.bytes).max(seen.bytes_max.unwrap_or(0))
}

/// The most a piece of work may add to its volumes.
pub fn growth(spec: &ComputeSpec) -> u64 {
    let mounts = spec.ext.volume_mounts.iter();
    let mib = mounts.map(|one| one.write_growth_mib);
    mib.fold(0u64, u64::saturating_add).saturating_mul(1 << 20)
}

/// What one storage domain holds and may come to hold, over every account that shares it: counted in one way for an
/// order that asks, for a notice and for an audit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    /// Everything that stands, each thing once and at its peak.
    pub peaks: u64,
    /// What is under way and may still be written.
    pub pending: u64,
    /// What may have been written since the last listing by what is over by now.
    pub unseen: u64,
    /// The strictest cap among the accounts, and never more than [`STORAGE_BOUND`].
    pub cap: u64,
    /// Why nobody can say what stands there.
    pub unknown: Option<Blocked>,
}

impl Stored {
    pub fn sum(&self) -> u64 {
        let all = [self.peaks, self.pending, self.unseen];
        all.into_iter().fold(0, u64::saturating_add)
    }

    /// Whether so much more may be stored: the whole stays below the cap. A sum that does not fit a number fits no
    /// cap, and nothing grows beside what nobody can count.
    pub fn fits(&self, growth: u64) -> Result<(), Blocked> {
        let sum = self.sum().saturating_add(growth);
        if sum >= self.cap {
            return Err(short(words::VOLUME_OVER_CAP, sum, self.cap));
        }
        self.unknown.clone().map_or(Ok(()), Err)
    }
}

/// The mount names this volume: by the provider's own id of it, or by the create that made it.
pub fn is_of(mount: &VolumeMount, volume: &VolumeUsageRow) -> bool {
    let id = &volume.resource.id;
    *id == mount.volume.to_hex() || volume.resource.create_key == mount.volume
}

/// Whether the work may mount its volumes now. One is mounted to be written by one at a time, as it was listed of
/// late, and only where the provider holds it to a size; one that is being deleted is not mounted again.
pub fn mounts_fit<'a>(
    spec: &ComputeSpec,
    account: &AccountRow,
    volumes: impl Iterator<Item = &'a VolumeUsageRow> + Clone,
) -> Result<(), Blocked> {
    let no = || Err(blocked(words::MOUNT));
    for mount in spec.ext.volume_mounts.iter().filter(|one| !one.scratch) {
        let here = |one: &&VolumeUsageRow| one.at() == account.at() && is_of(mount, one);
        let mut named = volumes.clone().filter(here);
        let Some(volume) = named.next() else {
            return no();
        };
        let free = matches!(volume.phase, VolumePhase::Detached | VolumePhase::Retained)
            && volume.mounted == Some(false);
        let writes = mount.mode == MountMode::ReadWrite;
        if !free || named.next().is_some() {
            return Err(blocked(words::VOLUME_HELD));
        }
        if writes && volume.bytes_max.is_none() {
            return no();
        }
    }
    Ok(())
}

/// What a volume that is listed is, by what the provider says of it. One whose delete was asked for stays so until it
/// is listed no more.
pub fn phase(seen: &VolumeObs, before: Option<VolumePhase>) -> VolumePhase {
    match (before, seen.mounted) {
        (Some(VolumePhase::Deleting), _) => VolumePhase::Deleting,
        (_, Some(true)) => VolumePhase::Mounted,
        (_, _) if !seen.scratch => VolumePhase::Retained,
        (_, Some(false)) => VolumePhase::Detached,
        // Nobody can say that it is free.
        (_, None) => VolumePhase::Doubt,
    }
}

/// When a volume is deleted by itself. Only what was made as scratch for a lease that is gone is, once nobody used it
/// for as long as the policy says, and only where the Owner set such a time; `None`: never.
pub fn reaped_at(volume: &VolumeUsageRow, policy: &FundingPolicyRow) -> Option<Moment> {
    use VolumePhase as P;
    let free = volume.scratch
        && volume.mounted == Some(false)
        && matches!(volume.phase, P::Detached | P::ReapDue | P::Deleting);
    let last = volume
        .last_used_at
        .filter(|_| free && policy.stale_volume_ms > 0)?;
    last.0.checked_add(policy.stale_volume_ms).map(Moment)
}
