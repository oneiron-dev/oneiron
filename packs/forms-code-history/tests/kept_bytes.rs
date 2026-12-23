//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-code-history` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_code_history as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::At>, Vec<pack_code_history::forms::At>>("At, every case");
    kept.holds::<forms::ChangeNamed, pack_code_history::forms::ChangeNamed>("ChangeNamed");
    kept.holds::<forms::ChangeOpenArgs, pack_code_history::forms::ChangeOpenArgs>("ChangeOpenArgs");
    kept.holds::<forms::CommitRecorded, pack_code_history::forms::CommitRecorded>("CommitRecorded");
    kept.holds::<Vec<forms::PathChange>, Vec<pack_code_history::forms::PathChange>>(
        "PathChange, every case",
    );
    kept.holds::<forms::PointerAdvanceArgs, pack_code_history::forms::PointerAdvanceArgs>(
        "PointerAdvanceArgs",
    );
    kept.holds::<forms::PointerAdvanced, pack_code_history::forms::PointerAdvanced>(
        "PointerAdvanced",
    );
    kept.holds::<forms::PointerReadArgs, pack_code_history::forms::PointerReadArgs>(
        "PointerReadArgs",
    );
    kept.holds::<forms::PointerSeen, pack_code_history::forms::PointerSeen>("PointerSeen");
    kept.holds::<forms::ReadArgs, pack_code_history::forms::ReadArgs>("ReadArgs");
    kept.holds::<Vec<forms::ReadWhat>, Vec<pack_code_history::forms::ReadWhat>>(
        "ReadWhat, every case",
    );
    kept.all_were_read();
}
