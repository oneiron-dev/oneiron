//! The moves of a lane, without a vault.

use super::*;
use crate::forms::{ForkKey, SeatEnd, StreamLeft};
use core_pack_api::base::fingerprint::Purpose;
use proptest::prelude::*;

const TTL: u64 = 10_000;

fn id(n: u64) -> Id {
    Id::of(Purpose::new("dispatch.lanes.tests"), &[&n.to_be_bytes()])
}

fn wood() -> ForkSpec {
    let place = core_pack_api::rows::scope::Place::whole_world(id(1));
    ForkSpec::wood_clone(place, id(2), None, HarnessWant::default())
}

fn fork(spec: ForkSpec) -> ForkRecord {
    let lane = spec.lane(this_vault(), id(3), id(4));
    made(lane, spec, None, Moment(0))
}

#[test]
fn a_brief_line_says_who_runs_on_what_and_no_name_forges_another_fork() {
    let mut active = summary(fork(wood()));
    active.state = ForkState::Active;
    let want = HarnessWant {
        model: Some("muse-ember-1.1\n], wood:x[active".into()),
        harness: None,
        effort: Some(CareEffort::Max),
    };
    let shadow = summary(fork(ForkSpec::shadow_clone(id(5), None, want)));
    let (room, child) = (id(2).short(), shadow.lane.lane.clone());
    assert_eq!(child, LaneId::Child(id(4)));
    let child = shadow.child.unwrap().short();
    assert_eq!(
        in_brief(&[active, shadow], 5),
        format!(
            "wood:{room}[active], shadow:{child}[waking:muse-ember-1.1woodxactive/max] (+3 more)"
        )
    );
}

fn asks(fork: &ForkRecord, run: u64) -> LaneClaimArgs {
    LaneClaimArgs {
        lane: fork.lane.clone(),
        run_id: id(run),
        home_term: 0,
        fork_incarnation: 0,
        ttl_ms: TTL,
        spec: None,
    }
}

fn claims(fork: &mut ForkRecord, run: u64, at: u64) -> Result<LaneClaimed, Refusal> {
    let args = asks(fork, run);
    claim(fork, &args, Moment(at))
}

#[track_caller]
fn taken(fork: &mut ForkRecord, run: u64, at: u64) -> ClaimFence {
    match claims(fork, run, at).unwrap() {
        LaneClaimed::Claimed(fence) => fence,
        other => panic!("run {run} is queued: {other:?}"),
    }
}

fn settled(fence: &ClaimFence, ended: bool) -> LaneSettleArgs {
    LaneSettleArgs {
        fence: fence.clone(),
        ended,
        native_thread_ref: None,
        takeaway: None,
    }
}

fn moves(fork: &ForkRecord, step: ForkLifecycle, fence: Option<&ClaimFence>) -> ForkLifecycleArgs {
    ForkLifecycleArgs {
        lane: fork.lane.clone(),
        step,
        fence: fence.cloned(),
    }
}

fn word<T: std::fmt::Debug>(answer: Result<T, Refusal>) -> Name {
    answer.unwrap_err().word
}

/// Reply #102 comes while #101 is at work: #101 goes on and settles, and is told that the next claim is due.
#[test]
fn an_arrival_never_touches_the_holders_fence_and_is_due_at_its_settle() {
    let mut fork = fork(wood());
    let first = taken(&mut fork, 101, 0);
    for arrival in 1..=2 {
        let heard = claims(&mut fork, 102, 5).unwrap();
        let queued = LaneClaimed::Queued {
            holder: id(101),
            generation: 1,
            queue_rev: arrival,
            expires_at: Moment(TTL),
        };
        assert_eq!(heard, queued);
    }
    let (fence, ttl_ms) = (first.clone(), TTL);
    let longer = renew(&mut fork, &LaneRenewArgs { fence, ttl_ms }, Moment(9)).unwrap();
    assert_eq!(longer.fence.expires_at, Moment(9 + TTL));
    let end = settle(&mut fork, &settled(&first, false)).unwrap();
    assert!(end.claim_due && end.state == ForkState::Waking);

    let next = taken(&mut fork, 102, 10);
    assert_eq!((next.generation, next.queue_rev), (2, 2));
    assert_eq!(
        word(settle(&mut fork, &settled(&first, false))),
        words::LANE_STALE
    );
    let end = settle(&mut fork, &settled(&next, false)).unwrap();
    assert!(!end.claim_due && end.state == ForkState::Sleeping);
}

#[test]
fn a_lapsed_a_restarted_and_a_rehomed_run_each_take_the_lane_at_a_new_generation() {
    let mut fork = fork(wood());
    let first = taken(&mut fork, 101, 0);
    assert_eq!(
        taken(&mut fork, 101, 1),
        first,
        "the same claim is the same fence"
    );
    let second = taken(&mut fork, 102, TTL + 1);
    let args = LaneRenewArgs {
        fence: first,
        ttl_ms: TTL,
    };
    assert_eq!(
        word(renew(&mut fork, &args, Moment(TTL + 2))),
        words::LANE_STALE
    );

    let mut again = asks(&fork, 102);
    again.fork_incarnation = 1;
    let Ok(LaneClaimed::Claimed(third)) = claim(&mut fork, &again, Moment(TTL + 3)) else {
        panic!("a run started again takes its own claim over")
    };
    assert_eq!(third.generation, second.generation + 1);
    let late = asks(&fork, 102);
    assert_eq!(
        word(claim(&mut fork, &late, Moment(TTL + 4))),
        words::LANE_STALE
    );

    let mut moved = asks(&fork, 103);
    moved.home_term = 1;
    assert!(matches!(
        claim(&mut fork, &moved, Moment(TTL + 5)),
        Ok(LaneClaimed::Claimed(ClaimFence {
            generation: 4,
            home_term: 1,
            ..
        }))
    ));
    assert_eq!(
        word(settle(&mut fork, &settled(&third, false))),
        words::LANE_STALE
    );
    assert_eq!(
        word(claim(&mut fork, &late, Moment(TTL * 9))),
        words::LANE_STALE
    );
}

#[test]
fn a_wood_clone_parks_wakes_folds_and_opens_again_and_a_stop_ends_only_its_holder() {
    let mut fork = fork(wood());
    let fence = taken(&mut fork, 100, 0);
    let park = ForkLifecycle::Park {
        native_thread_ref: Some("thread-7".into()),
        cursor: Some("turn-100".into()),
    };
    let blind = moves(&fork, park.clone(), None);
    assert_eq!(
        word(transition(&mut fork, &blind, Moment(1))),
        words::LANE_BUSY
    );
    let args = moves(&fork, park, Some(&fence));
    let parked = transition(&mut fork, &args, Moment(1)).unwrap();
    assert_eq!(parked.to, ForkState::Sleeping);

    let mut wakes = |strategy| {
        let args = moves(&fork, ForkLifecycle::Resume { strategy }, None);
        transition(&mut fork, &args, Moment(2)).unwrap()
    };
    let warm = wakes(WakeStrategy::W1);
    assert_eq!(warm.to, ForkState::Waking);
    assert_eq!(warm.native_thread_ref.as_deref(), Some("thread-7"));
    assert_eq!(warm.cursor.as_deref(), Some("turn-100"));
    assert_eq!(
        wakes(WakeStrategy::W3).native_thread_ref,
        None,
        "a fresh session"
    );

    let fold = moves(&fork, ForkLifecycle::Fold, None);
    assert_eq!(
        transition(&mut fork, &fold, Moment(3)).unwrap().to,
        ForkState::Folded
    );
    let resume = ForkLifecycle::Resume {
        strategy: WakeStrategy::W2,
    };
    let resume = moves(&fork, resume, None);
    assert_eq!(
        word(transition(&mut fork, &resume, Moment(4))),
        words::FORK_STATE
    );
    let reopen = moves(&fork, ForkLifecycle::Reopen, None);
    assert_eq!(
        transition(&mut fork, &reopen, Moment(5)).unwrap().to,
        ForkState::Waking
    );
    transition(&mut fork, &fold, Moment(6)).unwrap();
    let reply = taken(&mut fork, 101, 7);
    assert_eq!(
        fork.state,
        ForkState::Active,
        "reply 101 opens a folded fork"
    );

    let stop = moves(&fork, ForkLifecycle::Stop, None);
    let stopped = transition(&mut fork, &stop, Moment(8)).unwrap();
    assert_eq!((stopped.to, stopped.stop_rev), (ForkState::Sleeping, 1));
    assert_eq!(
        word(settle(&mut fork, &settled(&reply, true))),
        words::LANE_STALE
    );
    assert_eq!(taken(&mut fork, 103, 9).stop_rev, 1);
}

#[test]
fn a_shadow_clone_ends_for_good_and_keeps_a_bounded_takeaway() {
    let mut spec = ForkSpec::shadow_clone(id(4), None, HarnessWant::default());
    spec.settle.takeaway_max_bytes = 5;
    let mut fork = fork(spec);
    let fence = taken(&mut fork, 1, 0);
    claims(&mut fork, 2, 1).unwrap();
    let mut args = settled(&fence, true);
    args.takeaway = Some("aéééé".into());
    let end = settle(&mut fork, &args).unwrap();
    assert_eq!((end.state, end.claim_due), (ForkState::Ended, false));
    assert_eq!(
        fork.takeaway.as_deref(),
        Some("aéé"),
        "cut between two letters"
    );
    assert_eq!(word(claims(&mut fork, 2, 2)), words::FORK_ENDED);
    let reopen = moves(&fork, ForkLifecycle::Reopen, None);
    assert_eq!(
        word(transition(&mut fork, &reopen, Moment(2))),
        words::FORK_ENDED
    );
}

#[test]
fn a_takeaway_is_the_named_stream_else_the_last_text_and_never_a_secret() {
    let stream = |label, bytes: &[u8], used_a_secret| StreamLeft {
        label: Name::new(label),
        bytes: bytes.to_vec(),
        used_a_secret,
    };
    let said = |streams| {
        let (end, undone) = (SeatEnd::Ended, Vec::new());
        takeaway(
            &SeatEnded {
                end,
                undone,
                streams,
            },
            100,
        )
    };
    let report = || stream("tool.report", b"the report", false);
    let secret = || stream("tool.takeaway", b"a key", true);
    let binary = || stream("tool.image", &[0xff, 0xfe], false);
    assert_eq!(
        said(vec![report(), secret(), binary()]).as_deref(),
        Some("the report")
    );
    let named = stream("tool.takeaway", b"in short", false);
    assert_eq!(said(vec![named, report()]).as_deref(), Some("in short"));
    assert_eq!(said(vec![secret()]), None);
}

/// What lasts past one child has its own lane. The world of a conversation tells two forks apart, not two locks of one.
#[test]
fn a_lane_is_keyed_by_principal_and_fork_alone() {
    let (vault, me) = (this_vault(), id(3));
    let lane = |spec: &ForkSpec, child| spec.lane(vault, me, id(child)).lane;
    assert_eq!(lane(&wood(), 1), lane(&wood(), 2));
    let shadow = ForkSpec::shadow_clone(id(9), None, HarnessWant::default());
    assert_eq!(lane(&shadow, 1), LaneId::Child(id(1)));
    let mut second = wood();
    second.slot = Some("critic".into());
    assert_ne!(lane(&wood(), 1), lane(&second, 1));
    assert_ne!(wood().key(vault, me), wood().key(vault, id(8)));

    // A caller that keys by an id of its own for the vault meets the same lane.
    let other = id(77);
    let named = wood().lane(other, me, id(1));
    let met = here(&named, Some(&wood())).unwrap();
    assert_eq!(met, wood().lane(vault, me, id(1)));
    let wrong = LaneKey {
        lane: LaneId::Fork(id(5)),
        ..named
    };
    assert_eq!(word(here(&wrong, Some(&wood()))), words::FORK_INVALID);
    assert_eq!(ForkKey(fork_id(&met)), wood().key(vault, me));
}

fn fork_id(lane: &LaneKey) -> Id {
    match lane.lane {
        LaneId::Fork(id) => id,
        _ => panic!("the lane of a fork"),
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Whatever the order of claims, renewals, settles and stops, at most one of all the fences ever given still
    /// drives the lane, it is the newest, and the generation never goes back.
    #[test]
    fn one_fence_at_most_drives_a_lane(acts in proptest::collection::vec((0u8..4, 0u64..4, 0u64..9_000), 1..40)) {
        let mut fork = fork(wood());
        let (mut given, mut at) = (Vec::<ClaimFence>::new(), 0);
        for (act, run, later) in acts {
            at += later;
            let (generation, now) = (fork.generation, Moment(at));
            match act {
                0 => {
                    let args = asks(&fork, run);
                    if let Ok(LaneClaimed::Claimed(fence)) = claim(&mut fork, &args, now) {
                        given.push(fence);
                    }
                }
                1 => if let Some(fence) = given.last().cloned() {
                    let _ = renew(&mut fork, &LaneRenewArgs { fence, ttl_ms: TTL }, now);
                },
                2 => if let Some(fence) = given.get(run as usize).cloned() {
                    let _ = settle(&mut fork, &settled(&fence, false));
                },
                _ => {
                    let args = moves(&fork, ForkLifecycle::Stop, None);
                    transition(&mut fork, &args, now).unwrap();
                }
            }
            prop_assert!(fork.generation >= generation);
            let good: BTreeSet<_> = given.iter().filter(|f| held(&fork, f).is_ok()).map(|f| f.generation).collect();
            prop_assert!(good.len() <= 1 && good.iter().all(|g| *g == fork.generation));
        }
    }
}
