//! What must hold before anything is answered, and before anything leaves.
//!
//! How a box ends: Agent37 ends no instance at a moment of ours. `auto_delete_seconds` deletes an instance that has
//! been asleep or stopped for that long, an hour at the least, so the scheduler's own armed end stands beside it.

use crate::price::Stands;
use crate::wire::{Billing, Listing};
use crate::words;
use core_pack_api::CoreCalls;
use core_pack_api::base::register::{Name, Refusal};
use forms_compute::names::{PACK_COMPUTE, words as said};
use forms_compute::{FundingTier, IsolationTier, Switch, TerminationMode};

/// The fence of a box here, of both types: nobody proved yet what stands around a `vm` (VERIFY-B-1). It is offered for no
/// other.
pub const ISOLATION: IsolationTier = IsolationTier::Container;

/// An instance on which nothing is done sleeps after so long, and is deleted after so long asleep, which Agent37 takes from
/// an hour up.
pub const IDLE_SECONDS: u64 = 900;
pub const DELETE_SECONDS: u64 = 3_600;

pub const TERMINATION: TerminationMode = TerminationMode::IdleStopPlusArmedGuard {
    idle_stop_ms: IDLE_SECONDS * 1_000,
    delete_after_stop_ms: DELETE_SECONDS * 1_000,
};

/// From a create to ready: a margin of ours, which Agent37 does not promise.
pub const STARTUP_MS: u64 = 120_000;
/// A run as long as this pack offers; Agent37 names no longest.
pub const RUN_MS: std::ops::RangeInclusive<u64> = 1_000..=30 * 24 * 3_600_000;

/// What is held for: the run, and behind it the time Agent37 takes to end a box that nobody ends.
pub fn stands(run_ms: u64) -> Stands {
    Stands {
        startup_ms: STARTUP_MS,
        run_ms,
        end_ms: (IDLE_SECONDS + DELETE_SECONDS) * 1_000,
    }
}

/// The port is answered to the scheduler's pack alone, its reads too.
pub fn from_the_scheduler(core: &dyn CoreCalls) -> Result<(), Refusal> {
    if core.calling_pack() == Some(PACK_COMPUTE) {
        return Ok(());
    }
    let why = format!("the port is answered to the pack {PACK_COMPUTE} alone");
    Err(Refusal::new(words::NOT_THE_SCHEDULER, why))
}

/// A box that is not surely ended by its provider is never paid in cash, in whatever unit the ask counts.
pub fn is_cash(funding: &FundingTier) -> bool {
    matches!(funding, FundingTier::OnDemandCash { .. })
}

/// Why nothing is made from this wallet. It passes on a plain "no" to both alone: a wallet that fills itself is cash by
/// another name, and what Agent37 does not say is not taken for good.
pub fn wallet(billing: &Billing) -> Vec<Name> {
    let blocks = [
        (billing.auto_top_up != Switch::Off, words::AUTO_TOP_UP_ON),
        (billing.past_due != Some(false), words::PAST_DUE),
        (billing.balance.is_none(), said::PARTIAL_READING),
    ];
    let blocks = blocks.into_iter().filter(|(blocks, _)| *blocks);
    blocks.map(|(_, word)| word).collect()
}

/// Whether what is left in the wallet covers the most a box may cost; if not, the word, what it needs and what is left. What
/// other boxes may still cost is held for by the issuer of the money, who knows them.
pub fn covers(billing: &Billing, maximum: u64) -> Result<(), (Name, u64, u64)> {
    match billing.balance {
        Some(left) if left >= maximum => Ok(()),
        Some(left) => Err((words::BALANCE_TOO_LOW, maximum, left)),
        None => Err((said::PARTIAL_READING, maximum, 0)),
    }
}

/// Whether an instance of so much memory fits beside everything awake; if not, the word, what it needs and what is left.
pub fn fits(billing: &Billing, listed: &Listing, memory_gb: u64) -> Result<(), (Name, u64, u64)> {
    let known = billing.memory_limit_gb.zip(listed.awake_gb());
    let (limit, awake) = known.ok_or((said::PARTIAL_READING, memory_gb, 0))?;
    let left = limit.saturating_sub(awake);
    if memory_gb > left {
        return Err((said::QUOTA_EXHAUSTED, memory_gb, left));
    }
    Ok(())
}
