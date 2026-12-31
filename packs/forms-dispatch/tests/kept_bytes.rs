//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-agent-dispatch` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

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
    kept.holds::<forms::SeatEnded, pack_agent_dispatch::forms::SeatEnded>("SeatEnded");
    kept.holds::<forms::SeatNote, pack_agent_dispatch::forms::SeatNote>("SeatNote");
    kept.holds::<forms::SeatNoted, pack_agent_dispatch::forms::SeatNoted>("SeatNoted");
    kept.holds::<forms::SeatRun, pack_agent_dispatch::forms::SeatRun>("SeatRun");
    kept.holds::<forms::SpawnArgs, pack_agent_dispatch::forms::SpawnArgs>("SpawnArgs");
    kept.holds::<forms::Spawned, pack_agent_dispatch::forms::Spawned>("Spawned");
    kept.holds::<forms::StreamLeft, pack_agent_dispatch::forms::StreamLeft>("StreamLeft");
    kept.holds::<forms::WakeArgs, pack_agent_dispatch::forms::WakeArgs>("WakeArgs");
    kept.holds::<forms::WakeCarried, pack_agent_dispatch::forms::WakeCarried>("WakeCarried");
    kept.holds::<Vec<forms::TeamDecisionMode>, Vec<published::TeamDecisionMode>>(
        "TeamDecisionMode, every case",
    );
    kept.holds::<Vec<forms::TeamConvergence>, Vec<published::TeamConvergence>>(
        "TeamConvergence, every case",
    );
    kept.holds::<forms::TeamRoleSlip, published::TeamRoleSlip>("TeamRoleSlip");
    kept.holds::<forms::TeamRoleSpec, published::TeamRoleSpec>("TeamRoleSpec");
    kept.holds::<forms::TeamPromise, published::TeamPromise>("TeamPromise");
    kept.holds::<forms::TeamRecipe, published::TeamRecipe>("TeamRecipe");
    kept.holds::<forms::TeamCallerBounds, published::TeamCallerBounds>("TeamCallerBounds");
    kept.holds::<forms::TeamValidateArgs, published::TeamValidateArgs>("TeamValidateArgs");
    kept.holds::<forms::TeamRoleCard, published::TeamRoleCard>("TeamRoleCard");
    kept.holds::<forms::TeamApprovalCard, published::TeamApprovalCard>("TeamApprovalCard");
    kept.holds::<forms::TeamValidationReport, published::TeamValidationReport>(
        "TeamValidationReport",
    );
    kept.holds::<forms::TeamLaunchArgs, published::TeamLaunchArgs>("TeamLaunchArgs");
    kept.holds::<forms::TeamRoleSpawned, published::TeamRoleSpawned>("TeamRoleSpawned");
    kept.holds::<forms::TeamLaunched, published::TeamLaunched>("TeamLaunched");
    kept.holds::<Vec<forms::TeamOutcomeAnchor>, Vec<published::TeamOutcomeAnchor>>(
        "TeamOutcomeAnchor, every case",
    );
    kept.holds::<forms::TeamOutcomeArgs, published::TeamOutcomeArgs>("TeamOutcomeArgs");
    kept.holds::<forms::TeamOutcomeRecorded, published::TeamOutcomeRecorded>("TeamOutcomeRecorded");
    kept.holds::<forms::TeamOutcomeInput, published::TeamOutcomeInput>("TeamOutcomeInput");
    kept.all_were_read();
}
