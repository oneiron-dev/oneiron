//! What is left behind at a provider and costs: when a lease is ended and why, when a volume is deleted by itself, and
//! how much storage one cap lets in.

use crate::forms::rent::{ExecState, RentState, VolumeObs};
use crate::forms::seen::Blocked;
use crate::forms::{
    ComputeSpec, DomainStatus, ExecRow, FundingPolicyRow, VolumePhase, VolumeUsageRow,
};
use crate::names::words;
use crate::spec::short;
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
    running
        .map(|one| one.until)
        .fold(last_used, |last, until| last.max(until))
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
    pub done: bool,
    /// Its hold was given back, and it stands.
    pub unpaid: bool,
    /// Of the balance it draws on.
    pub status: DomainStatus,
}

/// Why the lease ends now; `None`: it goes on until [`ends_at`].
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
        (it.done, words::DONE),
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
    let mib = spec
        .ext
        .volume_mounts
        .iter()
        .map(|one| one.write_growth_mib);
    mib.fold(0u64, u64::saturating_add).saturating_mul(1 << 20)
}

/// Whether more may be stored: everything that stands at its peak, what is under way, and the growth stay below the
/// bound and the Owner's own cap. A sum that does not fit a number does not fit the cap.
pub fn storage_fits(
    peaks: impl IntoIterator<Item = u64>,
    pending: u64,
    growth: u64,
    owner_cap: u64,
) -> Result<(), Blocked> {
    let cap = STORAGE_BOUND.min(owner_cap);
    let all = peaks.into_iter().chain([pending, growth]);
    let sum = all.fold(0u64, u64::saturating_add);
    (sum < cap)
        .then_some(())
        .ok_or_else(|| short(words::VOLUME_OVER_CAP, sum, cap))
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
    let free = volume.scratch
        && volume.mounted == Some(false)
        && matches!(
            volume.phase,
            VolumePhase::Detached | VolumePhase::ReapDue | VolumePhase::Deleting
        );
    let last = volume.last_used_at.filter(|_| free)?;
    (policy.stale_volume_ms > 0)
        .then(|| last.0.checked_add(policy.stale_volume_ms).map(Moment))
        .flatten()
}
