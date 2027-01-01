//! A being's forks through the real Gate: who drives a lane, what a stopped and a settled child leaves, and that no
//! start of any archetype makes a task.

use crate::bench::{Bench, id, lead, wait};
use crate::seat::home;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_agent_dispatch::forms::*;
use pack_agent_dispatch::{kinds, verbs, words};
use pack_agent_loop::body::carry::LocalStepPlan;
use proofs_host::{Vault, refused};

fn want() -> HarnessWant {
    HarnessWant {
        model: Some("muse-ember-1.1".into()),
        harness: None,
        effort: Some(CareEffort::Max),
    }
}

fn claim(principal: Id, lane: LaneId, run: &str, spec: Option<ForkSpec>) -> LaneClaimArgs {
    LaneClaimArgs {
        lane: LaneKey {
            vault: this_vault(),
            principal,
            lane,
        },
        run_id: id(run),
        home_term: 0,
        fork_incarnation: 0,
        ttl_ms: 60_000,
        spec,
    }
}

fn forks(vault: &mut Vault, principal: Id, include_ended: bool, at: Place) -> ForksListed {
    let args = ForksListArgs {
        principal,
        include_ended,
        archetype: None,
        anchor: None,
        size: None,
            brief: false,
        driven_by: None,
        };
    vault.owner(verbs::FORKS_LIST, &args, at)
}

fn ends() -> LocalStepPlan {
    LocalStepPlan {
        end: SeatEnd::Ended,
        ..wait()
    }
}

/// A plain start of a child whose lane was claimed with a spec is that fork: the seat is handed the spec, the row
/// ends with the attempt, and the parent reads it at its next frame.
#[test]
fn a_shadow_clone_hands_its_spec_to_the_seat_and_goes_with_its_attempt() {
    let mut bench = Bench::today(lead(&[]));
    let (at, lead) = (bench.place, bench.agent);
    let specs = [
        (
            "shadow",
            ForkSpec::shadow_clone(id("attempt"), None, want()),
            3,
        ),
        ("worker", ForkSpec::worker(id("attempt"), want()), 2),
    ];
    for (name, spec, class) in specs {
        let child = bench.child(name);
        let args = claim(lead, LaneId::Child(child), "driver", Some(spec.clone()));
        let _: LaneClaimed = bench.vault.owner(verbs::LANE_CLAIM, &args, at);
        bench.script.script_child(child, vec![ends()]);
        bench.go(vec![bench.fork(("solo", None, None), name)]);

        let tries = bench.tries(child);
        let start = tries[0].child.as_ref().expect("a child's run");
        assert_eq!(start.fork_spec.as_ref(), Some(&spec));
        assert_eq!(
            forks(&mut bench.vault, lead, false, at).total,
            0,
            "{name} is gone"
        );
        let all = forks(&mut bench.vault, lead, true, at).forks;
        let fork = all.iter().find(|fork| fork.child == Some(child)).unwrap();
        assert_eq!((fork.state, &fork.spec), (ForkState::Ended, &spec));
        let args = InboxArgs {
            agent: lead,
            cursor: vec![],
            size: None,
        };
        let inbox: InboxShown = bench.vault.owner(verbs::INBOX, &args, at);
        let cause = Cause {
            kind: kinds::CHILD,
            row: RowKey::by_id(kinds::CHILD, child),
        };
        let heard = inbox.wakes.iter().filter(|wake| wake.cause == cause);
        let classes: Vec<u8> = heard.map(|wake| wake.class as u8).collect();
        assert_eq!(classes, [class], "{name}");
    }
    let tasks = bench.vault.rows_and_reopen();
    assert!(
        !tasks
            .iter()
            .any(|(key, _)| key.table.as_str().starts_with("tasks."))
    );
}

#[test]
fn a_stopped_child_is_not_run_again() {
    let mut bench = Bench::today(lead(&[]));
    let (at, lead, child) = (bench.place, bench.agent, bench.child("stopped"));
    let spec = ForkSpec::shadow_clone(child, None, want());
    let args = claim(lead, LaneId::Child(child), "driver", Some(spec));
    let _: LaneClaimed = bench.vault.owner(verbs::LANE_CLAIM, &args, at);
    let stop = ForkLifecycleArgs {
        lane: args.lane.clone(),
        step: ForkLifecycle::Stop,
        fence: None,
    };
    let moved: ForkLifecycleMoved = bench.vault.owner(verbs::FORK_TRANSITION, &stop, at);
    assert_eq!((moved.to, moved.stop_rev), (ForkState::Ended, 1));
    bench.go(vec![bench.fork(("solo", None, None), "stopped")]);
    assert!(bench.tries(child).is_empty());
    let ended = bench.vault.tables_holding(words::FORK_STOPPED.as_str().as_bytes());
    assert!(ended.iter().any(|table| table.starts_with("run.work")), "{ended:?}");
}

/// The power of the verb opens no lane of another being, and a fork of another place is not shown.
#[test]
fn a_member_drives_its_own_lanes_alone() {
    let mut bench = Bench::today(lead(&[]));
    let (at, agent) = (bench.place, bench.agent);
    let member = bench.vault.let_in("member", None);
    let powers = [verbs::LANE_CLAIM, verbs::FORKS_LIST, verbs::FORK_TRANSITION];
    bench
        .vault
        .give(Holder::person(member.person), None, &powers, Reach::At(at));
    let wood = ForkSpec::wood_clone(at, id("room"), None, want());
    let lane = |who| LaneId::Fork(wood.key(this_vault(), who).0);

    let theirs = claim(agent, lane(agent), "101", Some(wood.clone()));
    let _: LaneClaimed = bench.vault.owner(verbs::LANE_CLAIM, &theirs, at);
    let denied = bench
        .vault
        .call_as(&member.key, verbs::LANE_CLAIM, &theirs, at);
    assert_eq!(refused(denied).word, words::NOT_ALLOWED);
    let list = ForksListArgs {
        principal: agent,
        include_ended: true,
        archetype: None,
        anchor: None,
        size: None,
            brief: false,
        driven_by: None,
        };
    let denied = bench
        .vault
        .call_as(&member.key, verbs::FORKS_LIST, &list, at);
    assert_eq!(refused(denied).word, words::NOT_ALLOWED);

    let me = member.person.0;
    let mine = claim(me, lane(me), "101", Some(wood.clone()));
    let claimed: LaneClaimed = bench
        .vault
        .done_by(Some(member.key), verbs::LANE_CLAIM, &mine, at);
    assert!(matches!(claimed, LaneClaimed::Claimed(_)));
    let driven = |vault: &mut Vault, run: &str, generation| {
        let args = ForksListArgs {
            driven_by: Some(DrivenBy { run_id: id(run), generation }),
            ..ForksListArgs { principal: me, ..list.clone() }
        };
        let listed: ForksListed = vault.owner(verbs::FORKS_LIST, &args, at);
        listed.total
    };
    assert_eq!(driven(&mut bench.vault, "101", 1), 1);
    assert_eq!(driven(&mut bench.vault, "101", 2), 0);
    assert_eq!(driven(&mut bench.vault, "102", 1), 0);
    let again = claim(me, lane(me), "102", None);
    let queued: LaneClaimed = bench
        .vault
        .done_by(Some(member.key), verbs::LANE_CLAIM, &again, at);
    assert!(matches!(queued, LaneClaimed::Queued { queue_rev: 1, .. }));
    let listed = forks(&mut bench.vault, me, false, at);
    assert_eq!(
        (listed.total, listed.forks[0].state),
        (1, ForkState::Active)
    );
    assert_eq!(
        forks(&mut bench.vault, me, false, home()).total,
        1,
        "the wider place holds it"
    );
    let apart = crate::seat::elsewhere();
    assert_eq!(forks(&mut bench.vault, me, true, apart).total, 0);
}
