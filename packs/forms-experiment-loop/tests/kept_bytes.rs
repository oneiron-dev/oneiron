//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-experiment-loop` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;
include!("../../test_form_pairs.rs");

use forms_experiment_loop as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::AxisKind>, Vec<pack_experiment_loop::forms::AxisKind>>(
        "AxisKind, every case",
    );
    matching_forms! { kept, forms, pack_experiment_loop::forms;
        AxisMeasured, CandidateRef, CompareBytes, CompareRequest, Made, MakeRequest, Ran,
        RunMeasure, RunRequest,
    }
    kept.holds::<Vec<forms::Scorer>, Vec<pack_experiment_loop::forms::Scorer>>(
        "Scorer, every case",
    );
    kept.holds::<forms::Target, pack_experiment_loop::forms::Target>("Target");
    kept.holds::<Vec<forms::VerdictAsk>, Vec<pack_experiment_loop::forms::VerdictAsk>>(
        "VerdictAsk, every case",
    );
    kept.holds::<forms::VerdictRef, pack_experiment_loop::forms::VerdictRef>("VerdictRef");
    kept.holds::<forms::VerdictShown, pack_experiment_loop::forms::VerdictShown>("VerdictShown");
    kept.holds::<Vec<forms::VerdictWord>, Vec<pack_experiment_loop::forms::VerdictWord>>(
        "VerdictWord, every case",
    );
    kept.holds::<forms::Verdicts, pack_experiment_loop::forms::Verdicts>("Verdicts");
    kept.all_were_read();
}
