//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-agent-loop` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_agent_loop as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::ContextMade, pack_agent_loop::forms::ContextMade>("ContextMade");
    kept.holds::<Vec<forms::EarlierLines>, Vec<pack_agent_loop::forms::EarlierLines>>(
        "EarlierLines, every case",
    );
    kept.holds::<forms::HealSeen, pack_agent_loop::forms::HealSeen>("HealSeen");
    kept.holds::<forms::Replied, pack_agent_loop::forms::Replied>("Replied");
    kept.holds::<Vec<forms::RequestAction>, Vec<pack_agent_loop::forms::RequestAction>>(
        "RequestAction, every case",
    );
    kept.holds::<forms::RequestMade, pack_agent_loop::forms::RequestMade>("RequestMade");
    kept.holds::<forms::StepClosed, pack_agent_loop::forms::StepClosed>("StepClosed");
    kept.holds::<Vec<forms::StepEnd>, Vec<pack_agent_loop::forms::StepEnd>>("StepEnd, every case");
    kept.holds::<forms::StepOpened, pack_agent_loop::forms::StepOpened>("StepOpened");
    kept.holds::<Vec<forms::StepPart>, Vec<pack_agent_loop::forms::StepPart>>(
        "StepPart, every case",
    );
    kept.holds::<forms::StepRow, pack_agent_loop::forms::StepRow>("StepRow");
    kept.all_were_read();
}
