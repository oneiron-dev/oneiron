//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-code-verification` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_code_verification as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::CheckAnswer, pack_code_verification::forms::CheckAnswer>("CheckAnswer");
    kept.holds::<Vec<forms::CheckOutcome>, Vec<pack_code_verification::forms::CheckOutcome>>(
        "CheckOutcome, every case",
    );
    kept.holds::<Vec<forms::CheckPhase>, Vec<pack_code_verification::forms::CheckPhase>>(
        "CheckPhase, every case",
    );
    kept.holds::<forms::CheckRequest, pack_code_verification::forms::CheckRequest>("CheckRequest");
    kept.holds::<forms::Fence, pack_code_verification::forms::Fence>("Fence");
    kept.holds::<forms::NamedOutput, pack_code_verification::forms::NamedOutput>("NamedOutput");
    kept.all_were_read();
}
