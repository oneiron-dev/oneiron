//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-agent-voices` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_agent_voices as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::Clip, pack_agent_voices::forms::Clip>("Clip");
    kept.holds::<forms::CloneDelete, pack_agent_voices::forms::CloneDelete>("CloneDelete");
    kept.holds::<forms::CloneDeleted, pack_agent_voices::forms::CloneDeleted>("CloneDeleted");
    kept.holds::<forms::CloneLook, pack_agent_voices::forms::CloneLook>("CloneLook");
    kept.holds::<forms::CloneMade, pack_agent_voices::forms::CloneMade>("CloneMade");
    kept.holds::<forms::CloneMake, pack_agent_voices::forms::CloneMake>("CloneMake");
    kept.holds::<Vec<forms::CloneSeen>, Vec<pack_agent_voices::forms::CloneSeen>>(
        "CloneSeen, every case",
    );
    kept.holds::<forms::CloneTold, pack_agent_voices::forms::CloneTold>("CloneTold");
    kept.holds::<Vec<forms::TargetState>, Vec<pack_agent_voices::forms::TargetState>>(
        "TargetState, every case",
    );
    kept.holds::<Vec<forms::ToldOf>, Vec<pack_agent_voices::forms::ToldOf>>("ToldOf, every case");
    kept.holds::<forms::VoiceFor, pack_agent_voices::forms::VoiceFor>("VoiceFor");
    kept.holds::<Vec<forms::VoiceGiven>, Vec<pack_agent_voices::forms::VoiceGiven>>(
        "VoiceGiven, every case",
    );
    kept.all_were_read();
}
