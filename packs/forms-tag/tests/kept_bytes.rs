//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-tagging` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;
include!("../../test_form_pairs.rs");

use forms_tag as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::Antecedent, pack_tagging::forms::Antecedent>("Antecedent");
    kept.holds::<forms::ContextLink, pack_tagging::forms::ContextLink>("ContextLink");
    kept.holds::<forms::Envelope, pack_tagging::forms::Envelope>("Envelope");
    kept.holds::<Vec<forms::Freshness>, Vec<pack_tagging::forms::Freshness>>(
        "Freshness, every case",
    );
    kept.holds::<Vec<forms::MadeBy>, Vec<pack_tagging::forms::MadeBy>>("MadeBy, every case");
    matching_forms! { kept, forms, pack_tagging::forms;
        Mention, Mood, MoodPart, Observation, ReadArgs, ReadOutput,
    }
    kept.holds::<Vec<forms::Reading>, Vec<pack_tagging::forms::Reading>>("Reading, every case");
    kept.holds::<forms::Relation, pack_tagging::forms::Relation>("Relation");
    kept.holds::<forms::SpeakerLink, pack_tagging::forms::SpeakerLink>("SpeakerLink");
    kept.holds::<Vec<forms::SpeakerTarget>, Vec<pack_tagging::forms::SpeakerTarget>>(
        "SpeakerTarget, every case",
    );
    kept.holds::<forms::TurnObserved, pack_tagging::forms::TurnObserved>("TurnObserved");
    kept.holds::<forms::Vad, pack_tagging::forms::Vad>("Vad");
    kept.all_were_read();
}
