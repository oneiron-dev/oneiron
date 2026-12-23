//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-egress-policy` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_egress_policy as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::HelpRow, pack_egress_policy::forms::HelpRow>("HelpRow");
    kept.holds::<forms::JudgeArgs, pack_egress_policy::forms::JudgeArgs>("JudgeArgs");
    kept.holds::<Vec<forms::Tier>, Vec<pack_egress_policy::forms::Tier>>("Tier, every case");
    kept.holds::<forms::Verdict, pack_egress_policy::forms::Verdict>("Verdict");
    kept.all_were_read();
}
