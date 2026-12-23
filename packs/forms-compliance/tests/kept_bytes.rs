//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-compliance` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_compliance as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::AskReason>, Vec<pack_compliance::forms::AskReason>>(
        "AskReason, every case",
    );
    kept.holds::<forms::BasisFacts, pack_compliance::forms::BasisFacts>("BasisFacts");
    kept.holds::<forms::BasisValue, pack_compliance::forms::BasisValue>("BasisValue");
    kept.holds::<forms::Finding, pack_compliance::forms::Finding>("Finding");
    kept.holds::<forms::JudgeArgs, pack_compliance::forms::JudgeArgs>("JudgeArgs");
    kept.holds::<forms::PlaceObservation, pack_compliance::forms::PlaceObservation>(
        "PlaceObservation",
    );
    kept.holds::<forms::PlaceValue, pack_compliance::forms::PlaceValue>("PlaceValue");
    kept.holds::<forms::PublicationFacts, pack_compliance::forms::PublicationFacts>(
        "PublicationFacts",
    );
    kept.holds::<forms::ReceiverFacts, pack_compliance::forms::ReceiverFacts>("ReceiverFacts");
    kept.holds::<Vec<forms::RuleKind>, Vec<pack_compliance::forms::RuleKind>>(
        "RuleKind, every case",
    );
    kept.holds::<forms::RuleRef, pack_compliance::forms::RuleRef>("RuleRef");
    kept.holds::<forms::SenderFacts, pack_compliance::forms::SenderFacts>("SenderFacts");
    kept.holds::<forms::Verdict, pack_compliance::forms::Verdict>("Verdict");
    kept.holds::<forms::Verdicts, pack_compliance::forms::Verdicts>("Verdicts");
    kept.all_were_read();
}
