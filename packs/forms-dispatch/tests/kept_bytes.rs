//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-agent-dispatch` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_dispatch as forms;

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
    kept.all_were_read();
}
