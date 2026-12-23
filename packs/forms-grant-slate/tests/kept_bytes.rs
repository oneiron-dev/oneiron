//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-grant-slate` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_grant_slate as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::ActorKind>, Vec<pack_grant_slate::forms::ActorKind>>(
        "ActorKind, every case",
    );
    kept.holds::<forms::CharterBlock, pack_grant_slate::forms::CharterBlock>("CharterBlock");
    kept.holds::<Vec<forms::CharterRow>, Vec<pack_grant_slate::forms::CharterRow>>(
        "CharterRow, every case",
    );
    kept.holds::<forms::CharterSeen, pack_grant_slate::forms::CharterSeen>("CharterSeen");
    kept.holds::<forms::Description, pack_grant_slate::forms::Description>("Description");
    kept.holds::<forms::DiffAnswer, pack_grant_slate::forms::DiffAnswer>("DiffAnswer");
    kept.holds::<forms::DiffArgs, pack_grant_slate::forms::DiffArgs>("DiffArgs");
    kept.holds::<forms::DraftArgs, pack_grant_slate::forms::DraftArgs>("DraftArgs");
    kept.holds::<Vec<forms::Mode>, Vec<pack_grant_slate::forms::Mode>>("Mode, every case");
    kept.holds::<Vec<forms::Period>, Vec<pack_grant_slate::forms::Period>>("Period, every case");
    kept.holds::<Vec<forms::ReadAnswer>, Vec<pack_grant_slate::forms::ReadAnswer>>(
        "ReadAnswer, every case",
    );
    kept.holds::<Vec<forms::ReadArgs>, Vec<pack_grant_slate::forms::ReadArgs>>(
        "ReadArgs, every case",
    );
    kept.holds::<Vec<forms::RowAsk>, Vec<pack_grant_slate::forms::RowAsk>>("RowAsk, every case");
    kept.holds::<forms::RulingSeen, pack_grant_slate::forms::RulingSeen>("RulingSeen");
    kept.holds::<forms::SlateAnswer, pack_grant_slate::forms::SlateAnswer>("SlateAnswer");
    kept.holds::<forms::SlateRow, pack_grant_slate::forms::SlateRow>("SlateRow");
    kept.holds::<forms::SlateSeen, pack_grant_slate::forms::SlateSeen>("SlateSeen");
    kept.holds::<Vec<forms::SlateState>, Vec<pack_grant_slate::forms::SlateState>>(
        "SlateState, every case",
    );
    kept.holds::<Vec<forms::Subject>, Vec<pack_grant_slate::forms::Subject>>("Subject, every case");
    kept.holds::<forms::Thing, pack_grant_slate::forms::Thing>("Thing");
    kept.holds::<Vec<forms::Trait>, Vec<pack_grant_slate::forms::Trait>>("Trait, every case");
    kept.holds::<Vec<forms::Window>, Vec<pack_grant_slate::forms::Window>>("Window, every case");
    kept.holds::<Vec<forms::WordsState>, Vec<pack_grant_slate::forms::WordsState>>(
        "WordsState, every case",
    );
    kept.all_were_read();
}
