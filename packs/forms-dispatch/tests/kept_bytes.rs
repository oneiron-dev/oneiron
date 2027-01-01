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
    kept.all_were_read();
}
