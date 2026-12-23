//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-merge-queue` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_merge_queue as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::ContractOutputArgs, pack_merge_queue::forms::ContractOutputArgs>(
        "ContractOutputArgs",
    );
    kept.holds::<forms::EnterArgs, pack_merge_queue::forms::EnterArgs>("EnterArgs");
    kept.holds::<forms::Moved, pack_merge_queue::forms::Moved>("Moved");
    kept.holds::<Vec<forms::ProposalState>, Vec<pack_merge_queue::forms::ProposalState>>(
        "ProposalState, every case",
    );
    kept.all_were_read();
}
