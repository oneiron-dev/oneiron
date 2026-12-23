//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name in `pack-critic-review`, which asks, and in `pack-outcome-attribution`, which answers, and
//! written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_critic_review as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::ReliabilityAnswer, pack_critic_review::forms::ReliabilityAnswer>(
        "ReliabilityAnswer",
    );
    kept.holds::<forms::ReliabilityAnswer, pack_outcome_attribution::forms::ReliabilityAnswer>(
        "ReliabilityAnswer",
    );
    kept.holds::<forms::ReliabilityAsked, pack_critic_review::forms::ReliabilityAsked>(
        "ReliabilityAsked",
    );
    kept.holds::<forms::ReliabilityAsked, pack_outcome_attribution::forms::ReliabilityAsked>(
        "ReliabilityAsked",
    );
    kept.all_were_read();
}
