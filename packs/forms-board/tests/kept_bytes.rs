//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-context-board` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;
include!("../../test_form_pairs.rs");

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
    matching_forms! { kept, forms, pack_context_board::forms;
        Count, Cut, Delta, DeltaLine, FoldArgs, Folded, Frame, FrameLine, FrameSection,
    }
    kept.holds::<Vec<forms::Part>, Vec<pack_context_board::forms::Part>>("Part, every case");
    matching_forms! { kept, forms, pack_context_board::forms;
        RowsCut, SectionAnswer, SectionLayoutState, SectionRequest,
    }
    kept.holds::<Vec<forms::SectionView>, Vec<pack_context_board::forms::SectionView>>(
        "SectionView, every case",
    );
    kept.holds::<forms::TypedRow, pack_context_board::forms::TypedRow>("TypedRow");
    kept.holds::<Vec<forms::WhoFilter>, Vec<pack_context_board::forms::WhoFilter>>(
        "WhoFilter, every case",
    );
    kept.all_were_read();
}
