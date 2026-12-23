//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-model-routing` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_model_slot as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::LoginHandle, pack_model_routing::forms::LoginHandle>("LoginHandle");
    kept.holds::<forms::ModelHere, pack_model_routing::forms::ModelHere>("ModelHere");
    kept.holds::<forms::ModelLimits, pack_model_routing::forms::ModelLimits>("ModelLimits");
    kept.holds::<forms::Route, pack_model_routing::forms::Route>("Route");
    kept.holds::<forms::SlotDescribed, pack_model_routing::forms::SlotDescribed>("SlotDescribed");
    kept.holds::<forms::SlotRequest, pack_model_routing::forms::SlotRequest>("SlotRequest");
    kept.holds::<forms::SlotRequestOnRoute, pack_model_routing::forms::SlotRequestOnRoute>(
        "SlotRequestOnRoute",
    );
    kept.holds::<Vec<forms::StreamEvent>, Vec<pack_model_routing::forms::StreamEvent>>(
        "StreamEvent, every case",
    );
    kept.begins_with::<forms::SlotRequest>("SlotRequestOnRoute", "SlotRequest");
    kept.all_were_read();
}
