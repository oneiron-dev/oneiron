//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-lens` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;
include!("../../test_form_pairs.rs");

use forms_lens as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    matching_forms! { kept, forms, pack_lens::forms;
        ActionDecl, AtomCount, Checked, ExportArgs, Exported, LensFile, LiveAnswer, LiveRequest,
        Proposed, ReadDecl,
    }
    kept.holds::<Vec<forms::ReadRole>, Vec<pack_lens::forms::ReadRole>>("ReadRole, every case");
    kept.holds::<forms::Slot, pack_lens::forms::Slot>("Slot");
    kept.all_were_read();
}
