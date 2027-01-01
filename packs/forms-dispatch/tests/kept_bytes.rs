//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-agent-dispatch` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;
include!("../../test_form_pairs.rs");

use forms_dispatch as forms;
use pack_agent_dispatch::forms as published;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::Cause, pack_agent_dispatch::forms::Cause>("Cause");
    kept.holds::<forms::ChildStart, pack_agent_dispatch::forms::ChildStart>("ChildStart");
    kept.holds::<Vec<forms::MessageClass>, Vec<pack_agent_dispatch::forms::MessageClass>>(
        "MessageClass, every case",
    );
    kept.holds::<forms::Narrowing, pack_agent_dispatch::forms::Narrowing>("Narrowing");
    kept.holds::<Vec<forms::RunRef>, Vec<pack_agent_dispatch::forms::RunRef>>("RunRef, every case");
    kept.holds::<forms::SeatDescribed, pack_agent_dispatch::forms::SeatDescribed>("SeatDescribed");
    kept.holds::<Vec<forms::SeatEnd>, Vec<pack_agent_dispatch::forms::SeatEnd>>(
        "SeatEnd, every case",
    );
    matching_forms! { kept, forms, pack_agent_dispatch::forms;
        SeatEnded, SeatNote, SeatNoted, SeatRun, SpawnArgs, Spawned, StreamLeft, WakeArgs,
        WakeCarried,
    }
    kept.holds::<Vec<forms::TeamDecisionMode>, Vec<published::TeamDecisionMode>>(
        "TeamDecisionMode, every case",
    );
    kept.holds::<Vec<forms::TeamConvergence>, Vec<published::TeamConvergence>>(
        "TeamConvergence, every case",
    );
    matching_forms! { kept, forms, published;
        TeamRoleSlip, TeamRoleSpec, TeamPromise, TeamRecipe, TeamCallerBounds, TeamValidateArgs,
        TeamRoleCard, TeamApprovalCard, TeamValidationReport, TeamLaunchArgs, TeamRoleSpawned,
        TeamLaunched,
    }
    kept.holds::<Vec<forms::TeamOutcomeAnchor>, Vec<published::TeamOutcomeAnchor>>(
        "TeamOutcomeAnchor, every case",
    );
    kept.holds::<forms::TeamOutcomeArgs, published::TeamOutcomeArgs>("TeamOutcomeArgs");
    kept.holds::<forms::TeamOutcomeRecorded, published::TeamOutcomeRecorded>("TeamOutcomeRecorded");
    kept.holds::<forms::TeamOutcomeInput, published::TeamOutcomeInput>("TeamOutcomeInput");
    macro_rules! every_case {
        ($($name:ident),+ $(,)?) => {$(
            kept.holds::<Vec<forms::$name>, Vec<published::$name>>(concat!(stringify!($name), ", every case"));
        )+};
    }
    every_case! {
        CloneArchetype, ForkAnchor, CareEffort, ForkState, LaneId, SettleDelivery, LaneClaimed, WakeStrategy,
        ForkLifecycle,
    }
    matching_forms! { kept, forms, published;
        HarnessWant, LaneKey, ForkKey, ClaimFence, ForkSettlePolicy, ForkSpec, ForksListArgs, ForkSummary,
        ForksListed, LaneClaimArgs, LaneRenewArgs, LaneRenewed, LaneSettleArgs, LaneSettled, ForkLifecycleArgs,
        ForkLifecycleMoved,
    }
    kept.holds::<forms::ChildStart, published::ChildStart>("ChildStart with a fork spec");
    kept.holds::<forms::SeatRun, published::SeatRun>("SeatRun with a fork spec");
    for mark in [
        "SpawnInput with a fork spec",
        "SpawnInput of a definition with a fork spec",
    ] {
        kept.holds::<forms::SpawnInput, pack_agent_dispatch::fork_forms::SpawnInput>(mark);
    }
    kept.all_were_read();

    // A run with a spec is the bytes of the run without one, and then the spec.
    let hex = |mark: &str| {
        let lines = include_str!("../kept_bytes.tsv").lines();
        let mut of = lines.filter_map(|line| line.strip_prefix(mark)?.strip_prefix('\t'));
        of.next()
            .expect("the line")
            .split('\t')
            .next()
            .expect("hex")
            .to_owned()
    };
    for form in ["ChildStart", "SeatRun"] {
        let (before, now) = (hex(form), hex(&format!("{form} with a fork spec")));
        assert_eq!(
            now.strip_prefix(&before),
            Some(&*format!("01{}", hex("ForkSpec"))),
            "{form}"
        );
    }
}

/// Every machine finds a fork by the same id, so the id of one anchor never changes.
#[test]
fn the_key_of_a_fork_is_the_same_everywhere() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::Place;
    let id = |name: &str| Id::of(Purpose::new("kept"), &[name.as_bytes()]);
    let (vault, me) = (id("vault"), id("principal"));
    let attempt = forms::ForkAnchor::Attempt {
        task: Some(id("task")),
        attempt: id("attempt"),
    };
    let key = |anchor: &forms::ForkAnchor, slot| forms::fork_key(vault, me, anchor, slot);
    assert_eq!(
        key(&attempt, Some("critic")).to_hex(),
        "0134f513e10f799d4b2de38d1c32cf86dee5779633b29fb88e149d7cca1ee14c6b"
    );
    assert_ne!(key(&attempt, None), key(&attempt, Some("critic")));
    // The world of a conversation is in its place: two worlds are two forks, and one lane is one lock.
    let talk = |world| forms::ForkAnchor::Conversation {
        place: Place::whole_world(id(world)),
        room: id("room"),
        thread: None,
    };
    assert_ne!(key(&talk("one"), None), key(&talk("two"), None));
}
