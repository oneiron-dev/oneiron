//! Check the local type against both columns of each kept fixture. The first type checks
//! JSON ↔ Postcard; the second reads and re-encodes the Postcard bytes exactly.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_agent_voices::*;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds_postcard_of_publisher::<Clip, Clip>("Clip");
    kept.holds_postcard_of_publisher::<CloneDelete, CloneDelete>("CloneDelete");
    kept.holds_postcard_of_publisher::<CloneDeleted, CloneDeleted>("CloneDeleted");
    kept.holds_postcard_of_publisher::<CloneLook, CloneLook>("CloneLook");
    kept.holds_postcard_of_publisher::<CloneMade, CloneMade>("CloneMade");
    kept.holds_postcard_of_publisher::<CloneMake, CloneMake>("CloneMake");
    kept.holds_postcard_of_publisher::<Vec<CloneSeen>, Vec<CloneSeen>>("CloneSeen, every case");
    kept.holds_postcard_of_publisher::<CloneTold, CloneTold>("CloneTold");
    kept.holds_postcard_of_publisher::<Vec<TargetState>, Vec<TargetState>>(
        "TargetState, every case",
    );
    kept.holds_postcard_of_publisher::<Vec<ToldOf>, Vec<ToldOf>>("ToldOf, every case");
    kept.holds_postcard_of_publisher::<VoiceFor, VoiceFor>("VoiceFor");
    kept.holds_postcard_of_publisher::<Vec<VoiceGiven>, Vec<VoiceGiven>>("VoiceGiven, every case");
    kept.all_were_read();
}
