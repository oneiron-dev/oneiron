//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-recall-ranking` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

use forms_recall_ranking as forms;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::ArmAsked, pack_recall_ranking::forms::ArmAsked>("ArmAsked");
    kept.holds::<forms::ArmRow, pack_recall_ranking::forms::ArmRow>("ArmRow");
    kept.holds::<forms::ArmRows, pack_recall_ranking::forms::ArmRows>("ArmRows");
    // A line "before" a field is the form as it was sent before that field: it is still read, and written, so.
    kept.holds::<forms::AskArgs, pack_recall_ranking::forms::AskArgs>("AskArgs");
    kept.holds::<forms::AskArgs, pack_recall_ranking::forms::AskArgs>("AskArgs, before `plan`");
    kept.holds::<forms::AskArgs, pack_recall_ranking::forms::AskArgs>(
        "AskArgs, before `spread_stretches`",
    );
    kept.holds::<Vec<forms::Clock>, Vec<pack_recall_ranking::forms::Clock>>("Clock, every case");
    kept.holds::<forms::Cut, pack_recall_ranking::forms::Cut>("Cut");
    kept.holds::<Vec<forms::CutWhy>, Vec<pack_recall_ranking::forms::CutWhy>>("CutWhy, every case");
    kept.holds::<forms::Decision, pack_recall_ranking::plan::Decision>("Decision");
    kept.holds::<forms::Empty, pack_recall_ranking::forms::Empty>("Empty");
    kept.holds::<forms::Leg, pack_recall_ranking::plan::Leg>("Leg");
    kept.holds::<forms::LegMade, pack_recall_ranking::plan::LegMade>("LegMade");
    kept.holds::<Vec<forms::Mark>, Vec<pack_recall_ranking::forms::Mark>>("Mark, every case");
    kept.holds::<Vec<forms::ModelStage>, Vec<pack_recall_ranking::forms::ModelStage>>(
        "ModelStage, every case",
    );
    // A case that came after the first lines stands in a line of its own.
    kept.holds::<Vec<forms::Next>, Vec<pack_recall_ranking::plan::Next>>("Next, every case");
    kept.holds::<Vec<forms::Next>, Vec<pack_recall_ranking::plan::Next>>("Next, no exact hit");
    kept.holds::<forms::NotRun, pack_recall_ranking::plan::NotRun>("NotRun");
    kept.holds::<Vec<forms::Operation>, Vec<pack_recall_ranking::plan::Operation>>(
        "Operation, every case",
    );
    kept.holds::<forms::Part, pack_recall_ranking::forms::Part>("Part");
    kept.holds::<forms::Plan, pack_recall_ranking::plan::Plan>("Plan");
    kept.holds::<Vec<forms::PlanAsked>, Vec<pack_recall_ranking::plan::PlanAsked>>(
        "PlanAsked, every case",
    );
    kept.holds::<Vec<forms::PlanAsked>, Vec<pack_recall_ranking::plan::PlanAsked>>(
        "PlanAsked, shipped",
    );
    kept.holds::<forms::PlanRan, pack_recall_ranking::plan::PlanRan>("PlanRan");
    kept.holds::<forms::PlanVersion, pack_recall_ranking::plan::PlanVersion>("PlanVersion");
    kept.holds::<Vec<forms::Process>, Vec<pack_recall_ranking::plan::Process>>(
        "Process, every case",
    );
    kept.holds::<Vec<forms::Process>, Vec<pack_recall_ranking::plan::Process>>(
        "Process, a program shown in part",
    );
    kept.holds::<forms::ProgramStep, pack_recall_ranking::plan::ProgramStep>("ProgramStep");
    kept.holds::<forms::Ranked, pack_recall_ranking::plan::Ranked>("Ranked");
    kept.holds::<Vec<forms::Read>, Vec<pack_recall_ranking::forms::Read>>("Read, every case");
    kept.holds::<forms::ReadMade, pack_recall_ranking::forms::ReadMade>("ReadMade");
    kept.holds::<forms::Reply, pack_recall_ranking::forms::Reply>("Reply");
    kept.holds::<forms::Reply, pack_recall_ranking::forms::Reply>("Reply, before `plan`");
    kept.holds::<forms::Reply, pack_recall_ranking::forms::Reply>("Reply, before `served_as`");
    kept.holds::<forms::Reply, pack_recall_ranking::forms::Reply>("Reply, with `plan_version`");
    kept.holds::<forms::Round, pack_recall_ranking::plan::Round>("Round");
    kept.holds::<forms::Served, pack_recall_ranking::forms::Served>("Served");
    kept.holds::<forms::ServedAs, pack_recall_ranking::forms::ServedAs>("ServedAs");
    kept.holds::<Vec<forms::ServedText>, Vec<pack_recall_ranking::forms::ServedText>>(
        "ServedText, every case",
    );
    kept.holds::<Vec<forms::Signal>, Vec<pack_recall_ranking::forms::Signal>>("Signal, every case");
    kept.holds::<forms::TimeWindow, pack_recall_ranking::forms::TimeWindow>("TimeWindow");
    kept.holds::<Vec<forms::Why>, Vec<pack_recall_ranking::forms::Why>>("Why, every case");
    kept.all_were_read();
}
