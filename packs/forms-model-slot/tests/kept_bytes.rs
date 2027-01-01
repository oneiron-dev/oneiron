//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-model-routing` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;
include!("../../test_form_pairs.rs");

use forms_model_slot as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    matching_forms! { kept, forms, pack_model_routing::forms;
        LoginHandle, ModelHere, ModelLimits, Route, SlotDescribed, SlotRequest,
        SlotRequestOnRoute,
    }
    kept.holds::<Vec<forms::StreamEvent>, Vec<pack_model_routing::forms::StreamEvent>>(
        "StreamEvent, every case",
    );
    kept.begins_with::<forms::SlotRequest>("SlotRequestOnRoute", "SlotRequest");
    kept.all_were_read();
}
