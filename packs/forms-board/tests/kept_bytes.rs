//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-context-board` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_board as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::ActorClass>, Vec<pack_context_board::forms::ActorClass>>(
        "ActorClass, every case",
    );
    kept.holds::<forms::BuildArgs, pack_context_board::forms::BuildArgs>("BuildArgs");
    kept.holds::<forms::Cell, pack_context_board::forms::Cell>("Cell");
    kept.holds::<Vec<forms::CellValue>, Vec<pack_context_board::forms::CellValue>>(
        "CellValue, every case",
    );
    kept.holds::<forms::Count, pack_context_board::forms::Count>("Count");
    kept.holds::<forms::Cut, pack_context_board::forms::Cut>("Cut");
    kept.holds::<forms::Delta, pack_context_board::forms::Delta>("Delta");
    kept.holds::<forms::DeltaLine, pack_context_board::forms::DeltaLine>("DeltaLine");
    kept.holds::<forms::FoldArgs, pack_context_board::forms::FoldArgs>("FoldArgs");
    kept.holds::<forms::Folded, pack_context_board::forms::Folded>("Folded");
    kept.holds::<forms::Frame, pack_context_board::forms::Frame>("Frame");
    kept.holds::<forms::FrameLine, pack_context_board::forms::FrameLine>("FrameLine");
    kept.holds::<forms::FrameSection, pack_context_board::forms::FrameSection>("FrameSection");
    kept.holds::<Vec<forms::Part>, Vec<pack_context_board::forms::Part>>("Part, every case");
    kept.holds::<forms::RowsCut, pack_context_board::forms::RowsCut>("RowsCut");
    kept.holds::<forms::SectionAnswer, pack_context_board::forms::SectionAnswer>("SectionAnswer");
    kept.holds::<forms::SectionLayoutState, pack_context_board::forms::SectionLayoutState>(
        "SectionLayoutState",
    );
    kept.holds::<forms::SectionRequest, pack_context_board::forms::SectionRequest>(
        "SectionRequest",
    );
    kept.holds::<Vec<forms::SectionView>, Vec<pack_context_board::forms::SectionView>>(
        "SectionView, every case",
    );
    kept.holds::<forms::TypedRow, pack_context_board::forms::TypedRow>("TypedRow");
    kept.holds::<Vec<forms::WhoFilter>, Vec<pack_context_board::forms::WhoFilter>>(
        "WhoFilter, every case",
    );
    kept.all_were_read();
}
