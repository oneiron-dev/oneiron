//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-experiment-loop` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_experiment_loop as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::AxisKind>, Vec<pack_experiment_loop::forms::AxisKind>>(
        "AxisKind, every case",
    );
    kept.holds::<forms::AxisMeasured, pack_experiment_loop::forms::AxisMeasured>("AxisMeasured");
    kept.holds::<forms::CandidateRef, pack_experiment_loop::forms::CandidateRef>("CandidateRef");
    kept.holds::<forms::CompareBytes, pack_experiment_loop::forms::CompareBytes>("CompareBytes");
    kept.holds::<forms::CompareRequest, pack_experiment_loop::forms::CompareRequest>(
        "CompareRequest",
    );
    kept.holds::<forms::Made, pack_experiment_loop::forms::Made>("Made");
    kept.holds::<forms::MakeRequest, pack_experiment_loop::forms::MakeRequest>("MakeRequest");
    kept.holds::<forms::Ran, pack_experiment_loop::forms::Ran>("Ran");
    kept.holds::<forms::RunMeasure, pack_experiment_loop::forms::RunMeasure>("RunMeasure");
    kept.holds::<forms::RunRequest, pack_experiment_loop::forms::RunRequest>("RunRequest");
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
