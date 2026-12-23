//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-self-heal` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_self_heal as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::IssueCategory>, Vec<pack_self_heal::issue::IssueCategory>>(
        "IssueCategory, every case",
    );
    kept.holds::<forms::IssueRef, pack_self_heal::forms::IssueRef>("IssueRef");
    kept.holds::<forms::IssueSeen, pack_self_heal::forms::IssueSeen>("IssueSeen");
    kept.holds::<Vec<forms::IssueState>, Vec<pack_self_heal::forms::IssueState>>(
        "IssueState, every case",
    );
    kept.holds::<forms::Issues, pack_self_heal::forms::Issues>("Issues");
    kept.holds::<forms::IssuesArgs, pack_self_heal::forms::IssuesArgs>("IssuesArgs");
    kept.holds::<forms::ProposedFix, pack_self_heal::issue::ProposedFix>("ProposedFix");
    kept.all_were_read();
}
