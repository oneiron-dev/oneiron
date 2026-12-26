//! Check the shared forms against `pack-typed-judgments` and round-trip the remaining
//! label forms locally against their kept Postcard bytes and JSON.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_typed_judgments as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::AnswerRoute>, Vec<pack_typed_judgments::forms::AnswerRoute>>(
        "AnswerRoute, every case",
    );
    kept.holds::<forms::LabelledAnswer, pack_typed_judgments::forms::LabelledAnswer>(
        "LabelledAnswer",
    );
    kept.holds_postcard_of_publisher::<forms::LabelsAsked, forms::LabelsAsked>("LabelsAsked");
    kept.holds_postcard_of_publisher::<forms::LabelsShown, forms::LabelsShown>("LabelsShown");
    kept.holds_postcard_of_publisher::<forms::PlacedLabel, forms::PlacedLabel>("PlacedLabel");
    kept.holds::<Vec<forms::Rung>, Vec<pack_typed_judgments::values::Rung>>("Rung, every case");
    kept.all_were_read();
}
