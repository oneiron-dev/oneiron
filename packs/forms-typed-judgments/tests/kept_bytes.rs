//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type `pack-typed-judgments` publishes, or `pack-standing-questions` (whose name for a labelled answer is `LabelRow`),
//! and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_typed_judgments as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::AnswerRoute>, Vec<pack_typed_judgments::forms::AnswerRoute>>(
        "AnswerRoute, every case",
    );
    kept.holds::<Vec<forms::AnswerRoute>, Vec<pack_standing_questions::forms::AnswerRoute>>(
        "AnswerRoute, every case",
    );
    kept.holds::<forms::LabelledAnswer, pack_typed_judgments::forms::LabelledAnswer>(
        "LabelledAnswer",
    );
    kept.holds::<forms::LabelledAnswer, pack_standing_questions::forms::LabelRow>("LabelledAnswer");
    kept.holds::<forms::LabelsAsked, pack_standing_questions::forms::LabelsAsked>("LabelsAsked");
    kept.holds::<forms::LabelsShown, pack_standing_questions::forms::LabelsShown>("LabelsShown");
    kept.holds::<forms::PlacedLabel, pack_standing_questions::forms::PlacedLabel>("PlacedLabel");
    kept.holds::<Vec<forms::Rung>, Vec<pack_typed_judgments::values::Rung>>("Rung, every case");
    kept.holds::<Vec<forms::Rung>, Vec<pack_standing_questions::forms::Rung>>("Rung, every case");
    kept.all_were_read();
}
