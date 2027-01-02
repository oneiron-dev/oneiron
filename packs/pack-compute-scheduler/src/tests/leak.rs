//! What is left behind (CS-11): the bound on storage is strict, only scratch goes by itself, and nothing that only
//! looks at a box keeps it alive.

use super::made_up::*;
use crate::forms::rent::{ExecState, RentState, ResourceKind, ResourceRef, VolumeObs};
use crate::forms::*;
use crate::leak::*;
use crate::names::words;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use proofs_host::models::id;
use proptest::prelude::*;

const TIB: u64 = 1_099_511_627_776;

/// As the book makes one: the strictest cap, and never more than the bound.
fn stored(peaks: &[u64], pending: u64, cap: u64) -> Stored {
    Stored {
        peaks: peaks.iter().copied().fold(0, u64::saturating_add),
        pending,
        unseen: 0,
        cap: cap.min(STORAGE_BOUND),
        unknown: None,
    }
}

/// The bound, by the numbers around it.
#[test]
fn a_tebibyte_is_over_the_bound_and_a_byte_less_is_not() {
    let fits =
        |peaks: &[u64], pending, growth, cap| stored(peaks, pending, cap).fits(growth).is_ok();
    assert_eq!(STORAGE_BOUND, TIB);
    assert!(fits(&[TIB - 1], 0, 0, u64::MAX));
    assert!(!fits(&[TIB], 0, 0, u64::MAX));
    assert!(!fits(&[TIB + 1], 0, 0, u64::MAX));
    assert!(!fits(&[TIB - 1], 1, 0, u64::MAX) && !fits(&[TIB - 1], 0, 1, u64::MAX));
    assert!(fits(&[TIB - 3, 1], 0, 1, TIB) && !fits(&[TIB - 3, 1], 1, 1, TIB));
    assert!(!fits(&[], 0, 0, 0) && fits(&[], 0, 0, 1));
    // A sum beyond every number is over the bound, and does not start again at nothing.
    assert!(!fits(&[u64::MAX, 2], u64::MAX, u64::MAX, u64::MAX));
}

fn total() -> impl Strategy<Value = (Vec<u64>, u64, u64, u64)> {
    let cap = prop_oneof![Just(TIB), Just(u64::MAX), 1..2 * TIB];
    let few = prop::collection::vec(0u64..1_000, 0..4);
    (few, 0u64..1_000, 0u64..1_000, cap).prop_flat_map(|(few, pending, growth, cap)| {
        let rest = few.iter().sum::<u64>() + pending + growth;
        near(cap.min(TIB).saturating_sub(rest)).prop_map(move |one| {
            let peaks = few.iter().copied().chain([one]).collect();
            (peaks, pending, growth, cap)
        })
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn storage_is_let_in_exactly_below_both_caps((peaks, pending, growth, cap) in total()) {
        let sum: u128 = peaks.iter().chain([&pending, &growth]).map(|n| u128::from(*n)).sum();
        let below = sum < u128::from(cap.min(TIB));
        prop_assert_eq!(stored(&peaks, pending, cap).fits(growth).is_ok(), below);
        // What may have been written unseen takes the same room, and nothing grows beside what nobody can count.
        let unseen = Stored { unseen: growth, ..stored(&peaks, pending, cap) };
        prop_assert_eq!(unseen.fits(0).is_ok(), below);
        let unknown = Some(crate::spec::blocked(words::UNKNOWN_RESOURCE));
        let blind = Stored { unknown, ..stored(&peaks, pending, cap) };
        prop_assert!(blind.fits(growth).is_err());
    }

    /// Scratch of ours that nobody mounts goes once its time is over. Anything else stays, whatever it costs.
    #[test]
    fn only_stale_scratch_is_deleted_by_itself(
        scratch: bool,
        mounted in prop_oneof![Just(None), Just(Some(true)), Just(Some(false))],
        bytes in near(TIB),
        last in prop_oneof![Just(None), near(NOW.0).prop_map(|at| Some(Moment(at)))],
        stale in prop_oneof![Just(0u64), 1u64..1_000],
        before in prop_oneof![
            Just(None), Just(Some(VolumePhase::Detached)), Just(Some(VolumePhase::Deleting)),
            Just(Some(VolumePhase::Retained)), Just(Some(VolumePhase::Mounted)),
        ],
    ) {
        let seen = observed(scratch, mounted, bytes, last);
        let phase = phase(&seen, before);
        let volume = VolumeUsageRow { phase, ..row(&seen) };
        let policy = FundingPolicyRow { stale_volume_ms: stale, ..policy() };
        let goes = scratch && mounted == Some(false) && stale > 0;
        let due = last.filter(|_| goes).and_then(|last| last.0.checked_add(stale)).map(Moment);
        prop_assert_eq!(reaped_at(&volume, &policy), due);
    }

    /// A lease ends at the earlier of its two ends, and never a moment before both allow it to go on.
    #[test]
    fn a_lease_ends_exactly_when_its_time_or_its_use_is_over(
        stop_by in near(NOW.0 + HOUR), last in near(NOW.0), now in near(NOW.0 + 900_000),
        idle in 1u64..2_000_000, done in near(NOW.0 + 900_000),
    ) {
        let policy = FundingPolicyRow { max_idle_ms: idle, ..policy() };
        let (stop_by, last) = (Moment(stop_by), Moment(last));
        let state = RentState::Requested;
        let it = guarded(&state, stop_by, last);
        let over = why_end(&it, &policy, Moment(now)).is_some();
        prop_assert_eq!(over, ends_at(stop_by, last, &policy) <= Moment(now));
        prop_assert_eq!(looks_at(&it, &policy), ends_at(stop_by, last, &policy));
        // A word that it is no longer needed ends it when nobody took it back in time, and no later than the rest.
        let it = Guarded { done: Some(Moment(done)), ..it };
        let over = why_end(&it, &policy, Moment(now)).is_some();
        prop_assert_eq!(over, looks_at(&it, &policy) <= Moment(now));
    }
}

fn observed(
    scratch: bool,
    mounted: Option<bool>,
    bytes: u64,
    last_used_at: Option<Moment>,
) -> VolumeObs {
    VolumeObs {
        id: "volume-1".into(),
        incarnation: "1".into(),
        vault_tag: "ours".into(),
        lease_tag: "lease".into(),
        bytes,
        bytes_max: None,
        mounted,
        scratch,
        created_at: None,
        last_used_at,
    }
}

fn resource(kind: ResourceKind) -> ResourceRef {
    ResourceRef {
        kind,
        id: "thing-1".into(),
        incarnation: "1".into(),
        owner_tag: "ours".into(),
        create_key: id("create"),
        original_effect: id("effect"),
    }
}

fn row(seen: &VolumeObs) -> VolumeUsageRow {
    VolumeUsageRow {
        storage_domain: id("storage"),
        provider: crate::names::provider::STANDIN,
        account: id("acct-promo"),
        resource: resource(ResourceKind::Volume),
        peak_bytes: peak(seen, 0),
        bytes_max: seen.bytes_max,
        phase: VolumePhase::Detached,
        scratch: seen.scratch,
        mounted: seen.mounted,
        made_at: None,
        last_used_at: seen.last_used_at,
        seen_at: NOW,
        word: None,
    }
}

pub fn volume() -> VolumeUsageRow {
    row(&observed(false, Some(false), 5, None))
}

fn guarded(state: &RentState, stop_by: Moment, last_use: Moment) -> Guarded<'_> {
    Guarded {
        stop_by,
        last_use,
        state,
        ending: None,
        cancel: None,
        done: None,
        unpaid: false,
        status: DomainStatus::Open,
    }
}

#[test]
fn the_reason_of_an_end_is_the_first_that_holds() {
    let (far, policy) = (Moment(NOW.0 + 10 * HOUR), policy());
    let (up, stopped) = (
        RentState::Requested,
        RentState::Stopped {
            resource: resource(ResourceKind::Box),
            since: NOW,
        },
    );
    let why = |change: &dyn Fn(&mut Guarded<'_>)| {
        let mut it = guarded(&up, far, NOW);
        change(&mut it);
        why_end(&it, &policy, NOW)
    };
    assert_eq!(why(&|_| {}), None);
    assert_eq!(why(&|it| it.done = Some(NOW)), Some(words::DONE));
    assert_eq!(why(&|it| it.unpaid = true), Some(words::EXCESS));
    assert_eq!(why(&|it| it.stop_by = NOW), Some(words::EXPIRED));
    assert_eq!(why(&|it| it.last_use = Moment(0)), Some(words::IDLE));
    for (status, ends) in [
        (DomainStatus::EndAll, Some(words::END_ALL)),
        // What is paid for in full runs on, on a balance that takes nothing new.
        (DomainStatus::StopNew, None),
        (DomainStatus::Quarantined, None),
        (DomainStatus::Retired, None),
    ] {
        assert_eq!(why(&|it| it.status = status), ends);
    }
    assert_eq!(
        why_end(&guarded(&stopped, far, NOW), &policy, NOW),
        Some(words::IDLE)
    );
    let (back, over): (Name, Name) = (words::CANCELLED, words::DEADLINE);
    let it = Guarded {
        ending: Some(&over),
        cancel: Some(&back),
        ..guarded(&up, far, NOW)
    };
    assert_eq!(why_end(&it, &policy, NOW), Some(words::DEADLINE));
}

#[test]
fn a_command_that_may_still_run_is_a_use_and_one_that_ended_is_none() {
    let run = |state, until| ExecRow {
        lease: id("lease"),
        exec_id: id("command"),
        asked_by: id("person"),
        asked_at: NOW,
        until: Moment(until),
        state,
        exit: None,
        took_ms: None,
        out_len: 0,
    };
    let later = NOW.0 + 5_000;
    for state in [ExecState::Asked, ExecState::Running, ExecState::CannotTell] {
        assert_eq!(last_use(NOW, &[run(state, later)]), Moment(later));
        assert_eq!(last_use(NOW, &[run(state, 5)]), NOW);
    }
    for state in [ExecState::Exited, ExecState::TimedOut, ExecState::Refused] {
        assert_eq!(last_use(NOW, &[run(state, later)]), NOW);
    }
}

/// A volume is mounted only as it was listed of late, by nobody else, and to be written only where it cannot outgrow
/// what its provider holds it to.
#[test]
fn a_volume_is_mounted_by_one_at_a_time_and_written_only_within_a_bound() {
    let mount = |mode| {
        let mut asked = spec();
        asked.ext.volume_mounts.push(VolumeMount {
            volume: id("create"),
            version: id("v"),
            target: "/data".into(),
            mode,
            scratch: false,
            write_growth_mib: 1,
        });
        asked
    };
    let free = VolumeUsageRow {
        bytes_max: Some(9),
        ..row(&observed(false, Some(false), 5, None))
    };
    let said = |mode, rows: &[VolumeUsageRow]| {
        mounts_fit(&mount(mode), &account(), rows.iter()).map_err(|why| why.word)
    };
    let (ro, rw) = (MountMode::ReadOnly, MountMode::ReadWrite);
    assert_eq!(said(rw, std::slice::from_ref(&free)), Ok(()));
    let with = |change: &dyn Fn(&mut VolumeUsageRow)| {
        let mut one = free.clone();
        change(&mut one);
        [one]
    };
    let unbounded = with(&|v| v.bytes_max = None);
    assert_eq!(said(rw, &unbounded), Err(words::MOUNT));
    assert_eq!(said(ro, &unbounded), Ok(()));
    for mode in [ro, rw] {
        assert_eq!(said(mode, &[]), Err(words::MOUNT));
        assert_eq!(
            said(mode, &with(&|v| v.account = id("other"))),
            Err(words::MOUNT)
        );
        for held in [
            with(&|v| v.phase = VolumePhase::Deleting),
            with(&|v| v.mounted = Some(true)),
            with(&|v| v.mounted = None),
        ] {
            assert_eq!(said(mode, &held), Err(words::VOLUME_HELD));
        }
        let twice = [free.clone(), free.clone()];
        assert_eq!(said(mode, &twice), Err(words::VOLUME_HELD));
    }
}

/// The peak never falls: a volume that shrank was billed, and counted, at its largest.
#[test]
fn a_volume_counts_at_the_most_it_was_or_may_become() {
    let seen = |bytes, bytes_max| VolumeObs {
        bytes_max,
        ..observed(true, None, bytes, None)
    };
    assert_eq!(peak(&seen(5, None), 9), 9);
    assert_eq!(peak(&seen(5, Some(20)), 9), 20);
    assert_eq!(peak(&seen(50, Some(20)), 9), 50);
}
