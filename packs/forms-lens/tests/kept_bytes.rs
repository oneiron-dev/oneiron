//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-lens` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_lens as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::ActionDecl, pack_lens::forms::ActionDecl>("ActionDecl");
    kept.holds::<forms::AtomCount, pack_lens::forms::AtomCount>("AtomCount");
    kept.holds::<forms::Checked, pack_lens::forms::Checked>("Checked");
    kept.holds::<forms::ExportArgs, pack_lens::forms::ExportArgs>("ExportArgs");
    kept.holds::<forms::Exported, pack_lens::forms::Exported>("Exported");
    kept.holds::<forms::LensFile, pack_lens::forms::LensFile>("LensFile");
    kept.holds::<forms::LiveAnswer, pack_lens::forms::LiveAnswer>("LiveAnswer");
    kept.holds::<forms::LiveRequest, pack_lens::forms::LiveRequest>("LiveRequest");
    kept.holds::<forms::Proposed, pack_lens::forms::Proposed>("Proposed");
    kept.holds::<forms::ReadDecl, pack_lens::forms::ReadDecl>("ReadDecl");
    kept.holds::<Vec<forms::ReadRole>, Vec<pack_lens::forms::ReadRole>>("ReadRole, every case");
    kept.holds::<forms::Slot, pack_lens::forms::Slot>("Slot");
    kept.all_were_read();
}
