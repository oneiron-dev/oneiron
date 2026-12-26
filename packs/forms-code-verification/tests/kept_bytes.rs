//! Check the local type against both columns of each kept fixture. The first type checks
//! JSON ↔ Postcard; the second reads and re-encodes the Postcard bytes exactly.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_code_verification::*;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds_postcard_of_publisher::<CheckAnswer, CheckAnswer>("CheckAnswer");
    kept.holds_postcard_of_publisher::<Vec<CheckOutcome>, Vec<CheckOutcome>>(
        "CheckOutcome, every case",
    );
    kept.holds_postcard_of_publisher::<Vec<CheckPhase>, Vec<CheckPhase>>("CheckPhase, every case");
    kept.holds_postcard_of_publisher::<CheckRequest, CheckRequest>("CheckRequest");
    kept.holds_postcard_of_publisher::<Fence, Fence>("Fence");
    kept.holds_postcard_of_publisher::<NamedOutput, NamedOutput>("NamedOutput");
    kept.all_were_read();
}
